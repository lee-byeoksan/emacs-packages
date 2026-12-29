;;; eam-location.el --- Route session commands by location -*- lexical-binding: t; -*-
(require 'cl-lib)

(defun eam-location--selected ()
  "Return remote (HOST SESSION) for the current row, terminal or draft."
  (or (bound-and-true-p eam-host--identity)
      (and (boundp 'eam-host--identity)
           (bound-and-true-p eam-terminal--current)
           (buffer-live-p (eam-terminal-output eam-terminal--current))
           (buffer-local-value 'eam-host--identity
                               (eam-terminal-output eam-terminal--current)))
      (and (derived-mode-p 'eam-host-list-mode) (tabulated-list-get-id))))
(defun eam-location--remote (path)
  "Return (HOST LOCALNAME) for remote PATH, without connecting."
  (when (and path (file-remote-p path))
    (require 'eam-host)
    (list (eam-host--register path) (file-remote-p path 'localname))))
(defun eam-location--path (host path)
  "Represent HOST's PATH as an SSH TRAMP name."
  (require 'eam-host)
  (let* ((config (cdr (eam-host--config host)))
         (port (plist-get config :port)))
    (concat "/ssh:" (plist-get config :ssh)
            (when port (concat "#" port)) ":" path)))
(defun eam-location--context ()
  "Return the host of the current remote session or working directory."
  (or (car (eam-location--selected))
      (car (eam-location--remote default-directory))))
(provide 'eam-location)
;;; eam-location.el ends here
