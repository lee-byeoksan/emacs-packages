;;; eam-host.el --- Manage remote EAM sessions over SSH -*- lexical-binding: t; -*-
(require 'eam-terminal)
(require 'tabulated-list)
(require 'json)
(require 'tramp)

(defcustom eam-hosts nil
  "Optional SSH hosts: (NAME :ssh DESTINATION ...).
The list is optional; commands also accept ad-hoc SSH/TRAMP destinations.
Optional keys: :runtime (defaults to ~/.local/bin/eam-runtime), :port
(string), :root (defaults to ~/.eam/persistent), :directory (prompt default),
:installer (trusted local .run or Windows .zip), :claude and :codex (remote executables).
Use :windows t for native Windows (:arch defaults to win-x64).
Use :wsl t or :wsl \"Ubuntu-24.04\" for Windows OpenSSH.  Omit this key
for direct SSH into macOS, Linux or a WSL distribution."
  :type '(repeat (cons string plist)) :group 'eam)
(defcustom eam-host-ssh-executable "ssh"
  "Local OpenSSH executable." :type 'string :group 'eam)
(defcustom eam-host-timeout 20
  "Deadline in seconds for a management request. No automatic mutation retry."
  :type 'number :group 'eam)
(defvar eam-host--cache (make-hash-table :test #'equal))
(defvar eam-host--generation 0)
(defvar eam-host--last-start nil)
(defvar-local eam-host--identity nil)
(defvar-local eam-host--project nil)

(defvar eam-host--temporary-hosts nil
  "Ad-hoc hosts for this Emacs session; never written to user configuration.")
(defvar eam-host--history nil)
(defvar eam-host--project-default nil)
(defun eam-host--all ()
  (append eam-hosts
          (seq-remove (lambda (entry) (assoc (car entry) eam-hosts))
                      eam-host--temporary-hosts)))
(defun eam-host--config (name)
  (or (assoc name (eam-host--all)) (user-error "Unknown EAM host: %s" name)))
(defun eam-host--destination-valid-p (destination)
  (and (stringp destination)
       (string-match-p "\\`[A-Za-z0-9_][A-Za-z0-9_.@:-]*\\'" destination)))
(defun eam-host--register (input)
  "Resolve INPUT without connecting. Keep new destinations only in memory."
  (if (assoc input (eam-host--all)) input
    (let (destination port directory name (wsl (string-prefix-p "wsl:" input))
          (windows (string-prefix-p "win:" input)))
      (when (or windows wsl)
        (setq input (substring input 4))
        (when (string-prefix-p "/" input)
          (user-error "Use win:SSH-ALIAS or wsl:SSH-ALIAS for Windows OpenSSH")))
      (if (string-prefix-p "/" input)
          (let ((remote (tramp-dissect-file-name input)))
            (unless (and (equal (tramp-file-name-method remote) "ssh")
                         (not (tramp-file-name-hop remote))
                         (not (tramp-file-name-domain remote)))
              (user-error "Use a single-hop /ssh: path or an SSH alias with ProxyJump"))
            (setq destination (concat (when (tramp-file-name-user remote)
                                        (concat (tramp-file-name-user remote) "@"))
                                      (tramp-file-name-host remote))
                  port (tramp-file-name-port remote)
                  directory (tramp-file-name-localname remote)))
        (setq destination input))
      (unless (and (eam-host--destination-valid-p destination)
                   (or (null port) (and (string-match-p "\\`[0-9]+\\'" port)
                                        (<= 1 (string-to-number port) 65535))))
        (user-error "Enter an SSH alias, user@host, or /ssh:user@host:/path/"))
      (setq name (cond (windows (concat "win:" destination))
                       (wsl (concat "wsl:" destination))
                       (port (format "/ssh:%s#%s:" destination port))
                       (t destination)))
      (when (and (assoc name (eam-host--all))
                 (not (equal (plist-get (cdr (eam-host--config name)) :ssh) destination)))
        (user-error "Destination conflicts with configured host name: %s" name))
      (unless (assoc name (eam-host--all))
        (push (list name :ssh destination :port port :wsl wsl :windows windows) eam-host--temporary-hosts))
      ;; A path from TRAMP is a prompt default, never a project restriction.
      (when (and directory (not (string-empty-p directory)))
        (setq eam-host--project-default (cons name directory)))
      name)))
(defun eam-host--read ()
  (let* ((remote (and (file-remote-p default-directory)
                      (equal (file-remote-p default-directory 'method) "ssh")
                      default-directory))
         (input (completing-read "Machine (SSH, win:alias, wsl:alias or /ssh: path): " (eam-host--all)
                                 nil nil nil 'eam-host--history remote)))
    (eam-host--register (string-trim input))))
(defun eam-host--read-project (host)
  (read-string "Remote project (any accessible directory): "
               (or (and (equal host (car eam-host--project-default))
                        (cdr eam-host--project-default))
                   (plist-get (cdr (eam-host--config host)) :directory) "~/")))
(defun eam-host--quote (value)
  "Quote VALUE for the remote POSIX shell, independent of local shell."
  (concat "'" (replace-regexp-in-string "'" "'\\''" value t t) "'"))
(defcustom eam-host-auto-install 'ask
  "Install a missing runtime on foreground check, list or start requests.
The default asks once per installation.  Set to t for unattended setup on
trusted hosts, or nil to use only the explicit installation command.
Background refresh never installs software."
  :type '(choice (const ask) (const t) (const nil)) :group 'eam)
(defcustom eam-host-install-timeout 600
  "Seconds to allow for SSH upload, remote compilation and installation."
  :type 'number :group 'eam)
(defconst eam-host--missing "Runtime missing; use M-x eam-host-install")
(define-error 'eam-host-missing "Remote EAM runtime missing" 'user-error)

(defun eam-host--windows-p (host)
  (plist-get (cdr (eam-host--config host)) :windows))

(defun eam-host--display-directory (host path)
  "Windows OpenSSH cannot be used as a POSIX TRAMP filesystem."
  (if (or (eam-host--windows-p host) (plist-get (cdr (eam-host--config host)) :wsl))
      (expand-file-name "~/")
    (file-name-as-directory (eam-location--path host path))))

(defun eam-host--runtime (host)
  (or (plist-get (cdr (eam-host--config host)) :runtime) "~/.local/bin/eam-runtime"))

(defun eam-host--wsl-command (distro command)
  "Pass COMMAND through Windows OpenSSH to Bash in DISTRO, or t for default.
Only ASCII shell-independent data crosses cmd.exe or PowerShell.  Keep
stdin available for the package, JSON or the interactive terminal."
  (unless (or (eq distro t)
              (and (stringp distro)
                   (string-match-p "\\`[A-Za-z0-9_][A-Za-z0-9_.-]*\\'" distro)))
    (user-error "Use :wsl t or a WSL distribution name such as Ubuntu-24.04"))
  (let* ((payload (base64-encode-string (encode-coding-string command 'utf-8-unix) t))
         (line (concat "wsl.exe "
                       (unless (eq distro t) (concat "--distribution " distro " "))
                       "--cd ~ --exec /bin/bash -c \"exec /bin/bash <(echo "
                       payload " | base64 -d)\"")))
    (when (> (length line) 8000)
      (user-error "Windows SSH command too long; shorten the runtime or session path"))
    line))

(defun eam-host--ssh (host command &optional tty)
  "Build SSH arguments for COMMAND on HOST, optionally allocating a TTY."
  (let* ((config (cdr (eam-host--config host)))
         (destination (plist-get config :ssh))
         (runtime (eam-host--runtime host))
         (port (plist-get config :port)))
    (when (and (plist-get config :windows)
               (or (plist-get config :wsl) (plist-get config :runtime)))
      (user-error "Native Windows uses its managed executable without :wsl or :runtime"))
    (unless (and (eam-host--destination-valid-p destination)
                 (stringp runtime)
                 (or (string-prefix-p "/" runtime) (string-prefix-p "~/" runtime))
                 (not (string-match-p "[[:cntrl:]]" runtime))
                 (or (null port) (and (stringp port)
                                     (string-match-p "\\`[0-9]+\\'" port)
                                     (<= 1 (string-to-number port) 65535))))
      (user-error "Host requires a valid SSH destination, port and absolute or ~/ runtime path"))
    (append (list eam-host-ssh-executable
                  "-o" "BatchMode=yes" "-o" "ConnectTimeout=8"
                  "-o" "ServerAliveInterval=10" "-o" "ServerAliveCountMax=3")
            (when port (list "-p" port))
            (if tty '("-tt" "-e" "none") '("-T"))
            (list destination (if-let* ((distro (plist-get config :wsl)))
                                  (eam-host--wsl-command distro command)
                                command)))))

(defun eam-host--powershell (script &optional upload)
  "Keep SSH stdin free for binary data, JSON and terminal input."
  (let ((command (concat (if upload "pwsh.exe" "powershell.exe")
                         " -NoLogo -NoProfile -NonInteractive -EncodedCommand "
                         (base64-encode-string (encode-coding-string script 'utf-16le) t))))
    (when (> (length command) 8000) (user-error "Windows SSH command too long"))
    command))

(defun eam-host--windows-command (host action session)
  (unless (eq (equal action "attach") (and session t))
    (user-error "Only attach takes a session argument"))
  (eam-host--ssh
   host
   (eam-host--powershell
    (concat
     "$ErrorActionPreference='Stop';$base=Join-Path $env:LOCALAPPDATA 'EAM\\Host';"
     "$marker=Join-Path $base 'current.txt';"
     "if(!(Test-Path -LiteralPath $marker)){[Console]::WriteLine('EAM_MISSING');exit 44};"
     "$id=[IO.File]::ReadAllText($marker);"
     "if($id -notmatch '^[0-9a-f]{64}$'){throw 'Invalid EAM installation'};"
     "$exe=Join-Path (Join-Path $base $id) 'eam-runtime.exe';& $exe " action
     (when session
       (let* ((root (or (plist-get (cdr (eam-host--config host)) :root) "~/.eam/persistent"))
              (json (json-encode (list (cons 'root root) (cons 'session session)))))
         (concat " '" (base64-encode-string (encode-coding-string json 'utf-8-unix) t) "'")))
     ";exit $LASTEXITCODE"))
   session))

(defun eam-host--command (host action &optional session)
  (unless (member action '("probe" "list" "inspect" "start" "stop" "attach"))
    (error "Unknown host action"))
  (if (eam-host--windows-p host)
      (eam-host--windows-command host action session)
    (let* ((runtime (eam-host--runtime host))
           (exe (if (string-prefix-p "~/" runtime)
                    (concat "\"$HOME\"/" (eam-host--quote (substring runtime 2)))
                  (eam-host--quote runtime)))
           (command (concat "exec " exe " "
                            (mapconcat #'eam-host--quote
                                       (if session (list "host-attach" session)
                                         (list "host" action)) " "))))
      ;; Only the wrapper can report definite absence BEFORE the request runs.
      ;; Never replay a mutation after transport failure or an uncertain exit.
      (eam-host--ssh
       host (if session command
              (format "if [ ! -e %s ] && [ ! -L %s ]; then cat >/dev/null; echo EAM_MISSING; exit 44; fi; %s"
                      exe exe command))
       session))))

(defun eam-host--source-archive (file)
  "Pack just the runtime build inputs, excluding targets, settings and sessions."
  (let ((default-directory (eam-native--source))
        (process-environment (copy-sequence process-environment)))
    (setenv "COPYFILE_DISABLE" "1")
    (let ((inputs (append '("Cargo.toml" "Cargo.lock" "build-runtime.sh")
                          (mapcar (lambda (name) (file-relative-name name default-directory))
                                  (append (directory-files-recursively "src" "\\.rs\\'")
                                          (directory-files-recursively "web" "\\.\\(js\\|css\\|html\\)\\'"))))))
      (unless (and (seq-every-p (lambda (name)
                                  (and (file-regular-p name) (not (file-symlink-p name))
                                       (file-in-directory-p name default-directory))) inputs)
                   (zerop (apply #'call-process "tar" nil nil nil "--format=ustar" "-czf" file "--" inputs)))
        (user-error "Could not archive EAM runtime sources")))))

(defun eam-host--upload (host file mode)
  "Stream FILE directly into SSH without interpreting binary data in Emacs."
  (let* ((runtime (eam-host--runtime host))
         (root (or (plist-get (cdr (eam-host--config host)) :root) "~/.eam/persistent"))
         (script (with-temp-buffer
                   (insert-file-contents (expand-file-name (if (equal mode "windows") "windows/bootstrap.ps1" "bootstrap-host.sh") (eam-native--source)))
                   (buffer-string)))
         (digest (with-temp-buffer
                   (set-buffer-multibyte nil)
                   (insert-file-contents-literally file)
                   (secure-hash 'sha256 (current-buffer))))
         (args (list script "eam-install" mode digest root
                     (directory-file-name (file-name-directory runtime))))
         (ssh (eam-host--ssh
               host (if (equal mode "windows")
                        (eam-host--powershell (replace-regexp-in-string "@DIGEST@" digest script t t) t)
                      (concat "exec bash -c " (mapconcat #'eam-host--quote args " "))))))
    (eam-host--run-install host (append '("/bin/sh" "-c" "exec \"$@\" < \"$0\"") (list file) ssh))))

(defun eam-host--run-install (host command)
  (let ((deadline (+ (float-time) eam-host-install-timeout))
         process)
    (with-temp-buffer
      (unwind-protect
          (progn
            (setq process
                  (make-process
                   :name "eam-host-install" :buffer (current-buffer)
                   :command command
                   :connection-type 'pipe :coding 'utf-8-unix :noquery t :sentinel #'ignore
                   :filter (lambda (proc text)
                             (with-current-buffer (process-buffer proc)
                               (goto-char (point-max)) (insert text)
                               (when (> (buffer-size) 16384)
                                 (delete-region (point-min) (- (point-max) 16384)))))))
            (while (process-live-p process)
              (when (> (float-time) deadline)
                (user-error "Installation timed out on %s; check status before retrying" host))
              (accept-process-output process .1))
            (unless (and (eq (process-status process) 'exit)
                         (zerop (process-exit-status process)))
              (user-error "Installation failed on %s: %s" host (string-trim (buffer-string)))))
        (when (process-live-p process) (delete-process process))))))

;;;###autoload
(defun eam-host-install (host &optional installer)
  "Install or update the daemon on HOST and verify its protocol.
With a prefix argument, choose a trusted local .run or Windows .zip INSTALLER.
Otherwise use HOST's :installer or build from source (locally for Windows)."
  (interactive (list (eam-host--read)
                     (when current-prefix-arg
                       (let ((default-directory (expand-file-name "~/")))
                         (read-file-name "Local EAM installer: " nil nil t)))))
  (let* ((default-directory (expand-file-name "~/"))
         (windows (eam-host--windows-p host))
         (package (or installer (plist-get (cdr (eam-host--config host)) :installer)))
         (runtime (eam-host--runtime host)))
    (unless (equal (file-name-nondirectory runtime) "eam-runtime")
      (user-error "Managed installation requires a runtime named eam-runtime"))
    (when (and package (or (file-remote-p package) (not (file-regular-p package))
                           (not (file-readable-p package))))
      (user-error "Select a readable local EAM installer"))
    (message "Installing EAM on %s (%s); C-g cancels the local connection"
             host (cond (package "prebuilt") (windows "local Windows build") (t "remote Cargo build")))
    (if package (eam-host--upload host (expand-file-name package) (if windows "windows" "package"))
      (let ((archive (make-temp-file "eam-host-" nil (if windows ".zip" ".tar.gz"))))
        (unwind-protect
            (if windows
                (let ((arch (or (plist-get (cdr (eam-host--config host)) :arch) "win-x64")))
                  (unless (member arch '("win-x64" "win-arm64"))
                    (user-error "Use :arch win-x64 or win-arm64"))
                  (eam-host--run-install
                   host (list "/bin/bash" (expand-file-name "windows/build.sh" (eam-native--source))
                              arch archive))
                  (eam-host--upload host archive "windows"))
              (eam-host--source-archive archive)
              (eam-host--upload host archive "source"))
          (delete-file archive))))
    (let ((probe (eam-host--call-once host "probe" nil)))
      (unless (and (or (not windows) (equal (alist-get 'os probe) "windows"))
                   (alist-get 'os probe) (alist-get 'arch probe) (alist-get 'root probe))
        (user-error "Installation on %s could not be verified" host))
      (message "EAM ready on %s (%s/%s)" host (alist-get 'os probe) (alist-get 'arch probe))
      probe)))

(defun eam-host--request (host action request callback)
  "Call CALLBACK with (RESULT ERROR) exactly once, asynchronously."
  (let* ((command (eam-host--command host action))
         (default-directory (expand-file-name "~/"))
         (out (generate-new-buffer " *eam-host-output*"))
         (err (generate-new-buffer " *eam-host-error*"))
         (config (cdr (eam-host--config host))) process timer done)
    (condition-case failure
        (progn
          (setq process
                (make-process
                 :name (concat "eam-host-" host) :buffer out :stderr err
                 :command command :connection-type 'pipe :coding 'utf-8-unix :noquery t
                 :filter (lambda (proc text)
                           (with-current-buffer out
                             (if (> (+ (buffer-size) (length text)) (* 1024 1024))
                                 (progn (process-put proc 'failure "Host response exceeds 1 MiB")
                                        (delete-process proc))
                               (goto-char (point-max)) (insert text))))
                 :sentinel
                 (lambda (proc _event)
                   (when (and (not done) (memq (process-status proc) '(exit signal failed)))
                     (setq done t)
                     (when timer (cancel-timer timer))
                     (let (result problem)
                       (condition-case e
                           (progn
                             (when (or (process-get proc 'failure)
                                       (not (eq (process-status proc) 'exit))
                                       (not (zerop (process-exit-status proc))))
                               (error "%s" (or (process-get proc 'failure)
                                                (string-trim
                                                 (concat (with-current-buffer out (buffer-string))
                                                         (with-current-buffer err (buffer-string)))))))
                             (let ((reply (with-current-buffer out
                                            (goto-char (point-min))
                                            (json-parse-buffer :object-type 'alist :array-type 'list
                                                               :null-object nil :false-object nil))))
                               (unless (eq (alist-get 'host_protocol reply) 1)
                                 (error "Incompatible remote runtime; install the matching EAM build"))
                               (setq result (alist-get 'result reply))))
                         (error (setq problem
                                      (if (and (eq (process-status proc) 'exit)
                                               ;; PowerShell may map a native failure to 1.
                                               (or (= (process-exit-status proc) 44)
                                                   (and (or (plist-get config :wsl) (plist-get config :windows))
                                                        (= (process-exit-status proc) 1)))
                                               (member (with-current-buffer out (buffer-string))
                                                       '("EAM_MISSING\n" "EAM_MISSING\r\n")))
                                          eam-host--missing
                                        (error-message-string e)))))
                       (kill-buffer out) (kill-buffer err)
                       (funcall callback result problem))))))
          (when-let* ((stderr-process (get-buffer-process err)))
            (set-process-query-on-exit-flag stderr-process nil)
            (set-process-filter
             stderr-process
             (lambda (_proc text)
               (when (buffer-live-p err)
                 (with-current-buffer err
                   (goto-char (point-max)) (insert text)
                   (when (> (buffer-size) 8192)
                     (delete-region (point-min) (- (point-max) 8192))))))))
          (setq timer (run-at-time eam-host-timeout nil
                                   (lambda ()
                                     (when (process-live-p process)
                                       (process-put process 'failure "SSH request timed out; remote outcome is unverified")
                                       (delete-process process)))))
          (process-send-string process
                               (concat (json-encode
                                        (cons (cons 'root (or (plist-get config :root) "~/.eam/persistent"))
                                              request)) "\n"))
          (process-send-eof process)
          process)
      (error
       (unless done
         (setq done t)
         (when timer (cancel-timer timer))
         (when (process-live-p process) (delete-process process))
         (when (buffer-live-p out) (kill-buffer out))
         (when (buffer-live-p err) (kill-buffer err))
         (funcall callback nil (error-message-string failure)))
       nil))))

(defun eam-host--call-once (host action request)
  (let ((deadline (+ (float-time) eam-host-timeout 1)) done result failure process)
    (unwind-protect
        (progn
          (setq process (eam-host--request host action request
                                          (lambda (value problem)
                                            (setq result value failure problem done t))))
          ;; Let stderr and process sentinels drain even after stdout has closed.
          (while (not done)
            (when (> (float-time) deadline)
              (user-error "SSH request timed out; remote outcome is unverified"))
            (accept-process-output nil .05))
          (when (eq failure eam-host--missing)
            (signal 'eam-host-missing (list host eam-host--missing)))
          (when failure (user-error "%s: %s" host failure))
          result)
      (when (process-live-p process) (delete-process process)))))

(defun eam-host--call (host action request)
  (condition-case err
      (eam-host--call-once host action request)
    (eam-host-missing
     (unless (and (member action '("probe" "start" "list"))
                  (or (eq eam-host-auto-install t)
                      (and (eq eam-host-auto-install 'ask)
                           (yes-or-no-p
                            (format "Install EAM on %s via SSH (%s)? "
                                    host (cond ((eam-host--windows-p host)
                                                "native Windows user task, desktop sign-in required")
                                               ((plist-get (cdr (eam-host--config host)) :installer)
                                                "local installer")
                                               (t "upload sources and build remotely")))))))
       (signal (car err) (cdr err)))
     (let ((probe (eam-host-install host)))
       (if (equal action "probe") probe (eam-host--call-once host action request))))))

;;;###autoload
(defun eam-host-check (host)
  "Check SSH connectivity and the remote runtime without starting a CLI."
  (interactive (list (eam-host--read)))
  (let ((result (eam-host--call host "probe" nil)))
    (message "%s: %s/%s; sessions: %s" host (alist-get 'os result)
             (alist-get 'arch result) (alist-get 'root result))))

(defun eam-host--start (host request)
  ;; Retain the exact ID on timeout or C-g: retry must not duplicate a CLI.
  (setq eam-host--last-start (list host request))
  (let* ((result (eam-host--call host "start" request))
         (path (alist-get 'session result)))
    (setq eam-host--last-start nil)
    (message "Session saved on %s: %s" host path)
    (eam-host-attach host path)))
(defun eam-host--request-id ()
  (substring (secure-hash 'sha256 (prin1-to-string (list (current-time) (emacs-pid) (random)))) 0 32))

;;;###autoload
(defun eam-host-new (host provider directory &optional name)
  "Create a persistent CLI on HOST in remote DIRECTORY and attach."
  (interactive
   (let ((host (eam-host--read)))
     (list host (eam--read-provider)
           (eam-host--read-project host)
           (read-string "Session name: "))))
  (let* ((provider (eam--provider-name provider))
         (config (cdr (eam-host--config host)))
         (exe (plist-get config (if (equal provider "Claude") :claude :codex))))
    (eam-host--start host `((request_id . ,(eam-host--request-id))
                           (provider . ,provider) (directory . ,directory)
                           (name . ,(or name ""))
                           ,@(when exe `((executable . ,exe)))))))

;;;###autoload
(defun eam-host-retry-start ()
  "Retry the last unconfirmed creation with the SAME request ID."
  (interactive)
  (unless eam-host--last-start (user-error "No unconfirmed creation"))
  (apply #'eam-host--start eam-host--last-start))

(defun eam-host--selected ()
  (or eam-host--identity
      (and eam-terminal--current
           (buffer-live-p (eam-terminal-output eam-terminal--current))
           (buffer-local-value 'eam-host--identity (eam-terminal-output eam-terminal--current)))
      (tabulated-list-get-id)
      (user-error "Select a session in M-x eam-host-sessions")))

;;;###autoload
(defun eam-host-attach (host session)
  "Attach to a running remote SESSION; never create or resume a CLI."
  (interactive (eam-host--selected))
  (let* ((info (eam-host--call host "inspect" `((session . ,session))))
         (state (alist-get 'status info)) (metadata (alist-get 'metadata info))
         (identity (list host session))
         (existing (seq-find (lambda (s)
                               (and (buffer-live-p (eam-terminal-output s))
                                    (equal identity (buffer-local-value 'eam-host--identity
                                                                       (eam-terminal-output s)))))
                             eam-terminal--sessions)))
    (if (and existing (process-live-p (eam-terminal-process existing)))
        (progn (pop-to-buffer (eam-terminal-output existing)) existing)
      (unless (and (equal (alist-get 'state state) "running")
                   (zerop (or (alist-get 'attached_clients state) 0)))
        (user-error "Session is stopped, unverified, or attached elsewhere; refresh the list"))
      (let* ((command (eam-host--command host "attach" session))
             (eam-record-terminal nil)
             (eam-terminal--remote-display t)
             (terminal (eam-terminal-start (alist-get 'provider metadata)
                                           (car command) (cdr command)
                                           (expand-file-name "~/") existing)))
        (with-current-buffer (eam-terminal-output terminal)
          (setq-local eam-host--identity identity
                      eam-host--project (alist-get 'directory metadata)
                      default-directory (eam-host--display-directory host eam-host--project))
          (setf (eam-terminal-directory terminal) default-directory)
          (rename-buffer (format "*EAM %s: %s | %s*" host (alist-get 'name metadata)
                                 (alist-get 'directory metadata)) t)
          (setq-local header-line-format '(:eval (eam-host--header))))
        terminal))))

(defun eam-host--header ()
  (let ((process (and eam-terminal--current (eam-terminal-process eam-terminal--current))))
    (format "%s | %s | SSH %s | C-c a d detach; C-c a q to end CLI"
            (car eam-host--identity) eam-host--project
            (if (process-live-p process) "connected" "disconnected (CLI state unverified)"))))

;;;###autoload
(defun eam-host-resume (host session)
  "Resume a stopped EAM session's recorded conversation on the same HOST."
  (interactive (eam-host--selected))
  (eam-host--start host `((request_id . ,(eam-host--request-id)) (resume_session . ,session))))

;;;###autoload
(defun eam-host-stop (host session)
  "Stop the selected remote CLI, retaining its records."
  (interactive (eam-host--selected))
  (when (yes-or-no-p (format "Stop CLI on %s (%s)? " host session))
    (let ((result (eam-host--call host "stop" `((session . ,session)))))
      (unless (equal (alist-get 'state result) "stopped")
        (user-error "Remote stop is unverified; refresh before retrying"))
      (message "%s: CLI stopped; records retained" host))
    (when (derived-mode-p 'eam-host-list-mode) (eam-host-refresh))))

(defvar eam-host-list-mode-map
  (let ((map (make-sparse-keymap)))
    (set-keymap-parent map tabulated-list-mode-map)
    (define-key map (kbd "i") #'eam-host-install-here)
    (define-key map (kbd "g") #'eam-host-refresh)
    (define-key map (kbd "n") #'eam-host-new-here)
    (define-key map (kbd "RET") #'eam-host-visit)
    (define-key map (kbd "r") #'eam-resume)
    (define-key map (kbd "k") #'eam-quit)
    map))
(define-derived-mode eam-host-list-mode tabulated-list-mode "EAM-hosts"
  "Remote EAM sessions.  Use i to install or update, RET to attach or resume.
Use n to create, k to stop and g to refresh."
  (setq tabulated-list-format [("Machine" 16 t) ("State" 24 t) ("Provider" 8 t)
                               ("Name" 22 t) ("Remote project" 35 t) ("Checked" 19 t)])
  (tabulated-list-init-header))
(defun eam-host-new-here ()
  "Read the project on the machine under point without invoking TRAMP."
  (interactive)
  (let ((host (or (car (tabulated-list-get-id))
                  (when-let* ((row (tabulated-list-get-entry))) (aref row 0))
                  (eam-host--read))))
    (eam-host-new host (eam--read-provider)
                  (eam-host--read-project host) (read-string "Session name: "))))
(defun eam-host-install-here ()
  "Install or update the machine on this row, including rows without sessions."
  (interactive)
  (let ((host (or (car (tabulated-list-get-id))
                  (when-let* ((row (tabulated-list-get-entry))) (aref row 0))
                  (user-error "Select a machine"))))
    (when (yes-or-no-p (format "Install or update EAM on %s? " host))
      (eam-host-install host)
      (eam-host-refresh))))
(defun eam-host-visit ()
  (interactive)
  (pcase-let* ((`(,host ,session) (eam-host--selected))
               (info (eam-host--call host "inspect" `((session . ,session))))
               (state (alist-get 'state (alist-get 'status info))))
    (cond ((equal state "running") (eam-host-attach host session))
          ((member state '("stopped" "interrupted")) (eam-host-resume host session))
          (t (user-error "Remote state unverified; no CLI started")))))
(defvar-local eam-host--list-host nil)
(defvar-local eam-host--detached-only nil)
(defun eam-host--list-configs ()
  (if eam-host--list-host (list (eam-host--config eam-host--list-host))
    (eam-host--all)))
(defun eam-host--sessions-for (host &optional detached-only)
  (pop-to-buffer (get-buffer-create (format "*EAM sessions: %s*" host)))
  (unless (derived-mode-p 'eam-host-list-mode) (eam-host-list-mode))
  (setq-local eam-host--list-host host
              eam-host--detached-only detached-only
              default-directory (eam-host--display-directory host "~/"))
  (eam-host-refresh))
(defun eam-host--resume-picker (host provider &optional id)
  "Select only an EAM-managed conversation, across all projects on HOST."
  (let (choices)
    (dolist (entry (alist-get 'sessions (eam-host--call host "list" nil)))
      (when (and (equal (alist-get 'provider entry) provider)
                 (member (alist-get 'state entry) '("stopped" "interrupted")))
        (let* ((path (alist-get 'session entry))
               (info (eam-host--call host "inspect" `((session . ,path))))
               (resume-id (alist-get 'resume_id (alist-get 'metadata info))))
          (when (and resume-id (or (null id) (equal id resume-id)))
            (push (cons (format "%s | %s | %s" (alist-get 'name entry)
                                (alist-get 'directory entry) path) path) choices)))))
    (unless choices (user-error "No resumable EAM sessions on %s" host))
    (eam-host-resume host (cdr (assoc (completing-read "Resume EAM session: " choices nil t) choices)))))
(defun eam-host--render ()
  (let (rows)
    (dolist (config (eam-host--list-configs))
      (let* ((host (car config)) (cache (gethash host eam-host--cache))
             (problem (plist-get cache :error))
             (pending (plist-get cache :pending))
             (checked (or (plist-get cache :checked) "—"))
             (sessions (if eam-host--detached-only
                           (seq-filter (lambda (entry)
                                         (and (equal (alist-get 'state entry) "running")
                                              (zerop (or (alist-get 'attached_clients entry) 0))))
                                       (plist-get cache :sessions))
                         (plist-get cache :sessions))))
        (dolist (entry sessions)
          (push (list (list host (alist-get 'session entry))
                      (vector host (cond (problem "unreachable (cached)") (pending "checking (cached)")
                                         ((equal (alist-get 'state entry) "running")
                                          (if (> (or (alist-get 'attached_clients entry) 0) 0) "attached" "detached"))
                                         (t (or (alist-get 'state entry) "unknown")))
                              (or (alist-get 'provider entry) "") (or (alist-get 'name entry) "")
                              (or (alist-get 'directory entry) "") checked)) rows))
        (when (or problem pending (not sessions) (plist-get cache :unverified))
          (push (list nil (vector host (cond ((eq problem eam-host--missing) "missing · i install") (problem "unreachable") (pending "checking")
                                            ((plist-get cache :unverified) "unverified sessions") (t "no sessions"))
                                  "" "" (or problem "") checked)) rows))))
    (setq tabulated-list-entries (nreverse rows))
    (tabulated-list-print t)))
(defun eam-host-refresh ()
  "Query machines independently; one unreachable machine cannot hide others."
  (interactive)
  (let ((buffer (current-buffer)) (generation (cl-incf eam-host--generation)))
    (dolist (config (eam-host--list-configs))
      (let ((host (car config)))
        (puthash host (plist-put (gethash host eam-host--cache) :pending t) eam-host--cache)
        (condition-case err
            (eam-host--request
             host "list" nil
             (lambda (result problem)
               (when (= generation eam-host--generation)
                 (let ((cache (gethash host eam-host--cache)))
                   (setq cache (plist-put cache :pending nil)
                         cache (plist-put cache :error problem))
                   (unless problem
                     (setq cache (plist-put cache :sessions (alist-get 'sessions result))
                           cache (plist-put cache :unverified (alist-get 'unverified result))
                           cache (plist-put cache :checked (format-time-string "%F %T"))))
                   (puthash host cache eam-host--cache))
                 (when (buffer-live-p buffer)
                   (with-current-buffer buffer (eam-host--render))))))
          (error (puthash host (list :error (error-message-string err)) eam-host--cache)))))
    (eam-host--render)))
;;;###autoload
(defun eam-host-sessions (&optional add-host)
  "List sessions across all known hosts and projects.
With prefix ADD-HOST, prompt for another SSH/TRAMP destination.
With no known hosts, prompt automatically. Ad-hoc hosts live only in memory."
  (interactive "P")
  (when (or add-host (not (eam-host--all))) (eam-host--read))
  (pop-to-buffer (get-buffer-create "*EAM machines*"))
  (unless (derived-mode-p 'eam-host-list-mode) (eam-host-list-mode))
  (eam-host-refresh))
(dolist (command '(eam-host-list-mode eam-host-refresh eam-host-visit eam-host-new-here eam-host-install-here))
  (put command 'completion-predicate #'ignore))
(provide 'eam-host)
;;; eam-host.el ends here
