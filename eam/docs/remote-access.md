# 원격 터미널 접속

한 대의 PC에서 실행 중인 지속 세션을 Android·다른 PC의 브라우저에서 선택하고 조작한다. 폴더 탐색·생성 후 Claude 또는 Codex 세션을 새로 시작할 수도 있다. CLI 화면을 그대로 전달하므로 승인 요청도 터미널에서 응답한다.

## 원격 머신을 Emacs에서 관리하기

`eam-host`는 SSH로 연결한 여러 머신에서 **eam으로 만든 지속 세션**을 생성·조회·재접속·재개하는 초기 구현이다. 아래의 웹 접속 기능과 독립적으로 사용한다. Windows OpenSSH의 `win:`은 Windows용 데몬과 CLI를 직접 실행한다. 기존 일반 SSH/tmux 세션은 편입하지 않는다.

| 원격 환경 | 입력 예시 | 실행 환경 및 프로젝트 경로 |
|---|---|---|
| macOS | `mac-studio` | macOS용 런타임, `/Users/me/project` |
| Linux | `dev@linux-dev` | Linux용 런타임, `/home/me/project` |
| Windows OpenSSH | `win:me@win-pc` | Windows 네이티브, `C:/src/project` 또는 `~/project` |
| Windows OpenSSH + WSL2 | `wsl:me@win-pc` | 로그인한 계정의 기본 WSL2 배포판, `/home/me/project` 또는 `/mnt/c/src/project` |
| WSL2 내부의 sshd | `wsl-dev` | Linux SSH와 동일 |

### Windows 네이티브 설치

1. Windows 11에서 OpenSSH Server와 Windows PowerShell, PowerShell 7, 작업 스케줄러를 준비한다. 설치 ZIP은 SSH에서 `pwsh.exe`로 수신한다. 일반 제어와 터미널 연결에는 `powershell.exe`를 사용한다. SSH 계정으로 데스크톱에 로그인하고 Windows용 Codex 또는 Claude 실행 파일을 설치해 로그인한다. PowerShell 정책이 로컬 설치 스크립트 실행을 허용해야 한다.
2. 로컬에서 `ssh -o BatchMode=yes win-pc whoami`로 SSH 접근을 확인한다. `M-x eam-host-check`에서 `win:win-pc`를 입력하고 설치에 동의한다. Emacs 쪽에 Bash, zip, .NET 10 SDK가 필요하며 첫 빌드 때 NuGet에서 Windows 런타임을 받는다. 원격에는 WSL, Rust, .NET SDK가 필요 없다.
3. 기본 대상은 x64다. ARM64는 아래 설정에 `:arch "win-arm64"`를 추가한다. 미리 빌드하려면 저장소 루트에서 `bash eam/native/windows/build.sh win-x64 eam-win-x64.zip`을 실행한다. `C-u M-x eam-host-install` 또는 `:installer`에 신뢰할 수 있는 ZIP을 지정하면 로컬 빌드를 생략한다.
4. `M-x eam-host-new`로 같은 별칭과 프로젝트 폴더를 선택한다. CLI는 작업 스케줄러 사용자 환경의 PATH, 홈의 .local/bin, Codex의 표준 npm 설치 위치에서 찾는다. 필요하면 `:codex` 또는 `:claude`에 .exe 절대 경로를 지정한다. .cmd나 .ps1 래퍼는 실행하지 않는다.

SSH로 받은 ZIP의 SHA-256을 확인하고 `%LOCALAPPDATA%\EAM\Host`에 설치한다. `EAM-Host-<사용자 SID>`는 해당 사용자 권한으로 요청 시 실행하는 작업이다. 암호를 저장하거나 로그인 시 자동 시작하지 않는다. Windows 로그인 세션이 유지되는 동안 SSH 화면을 닫고 다시 연결할 수 있도록 설계했다. 로그아웃·재부팅·데몬 종료 시 CLI도 종료될 수 있다. 업데이트 전 모든 Windows EAM CLI를 종료한다. 제거할 때는 CLI를 종료한 후 작업 스케줄러에서 해당 작업을 중지하고 삭제한 뒤 설치 폴더만 지운다. 세션 기록은 기본적으로 사용자 홈의 `.eam/persistent`에 남는다.

네이티브 경로는 `:runtime`이나 `:wsl`과 함께 사용할 수 없다. 사용자 전용 로컬 드라이브 경로를 사용한다. 원격 프로젝트는 직접 입력하며 Windows OpenSSH에서 POSIX TRAMP 경로로 변환하지 않는다.

### 선택 사항으로 WSL2에 설치하기

WSL2를 사용할 경우 해당 Windows 계정에서 배포판 초기 설정을 마쳐야 한다.
`wsl:win-pc`로 입력하면 Windows의 `wsl.exe`를 거쳐 기본 배포판에 연결한다.
특정 배포판을 고르려면 아래 설정에서 `:wsl "Ubuntu-24.04"`처럼 지정한다.
Windows의 SSH 서버 하나로 설치, 조회, 생성, 연결과 종료가 가능하며 배포판 내부에 별도 sshd를 설치할 필요가 없다.
이 경로에서는 Linux 파일 시스템에 접근할 때 Windows SSH의 TRAMP 기능을 사용할 수 없으므로
프로젝트 경로를 직접 입력한다. 관리 데몬과 세션 기록은 배포판 내부의 홈 디렉터리에 둔다.

### macOS·Linux·WSL2에 SSH로 설치하기

1. 로컬에서 `ssh -o BatchMode=yes linux-dev true`가 성공하는지 확인한다. SSH 별칭, 키, 호스트 키 신뢰 설정은 기존 OpenSSH 설정을 사용한다. Windows OpenSSH는 `ssh -o BatchMode=yes win-pc wsl.exe --list --verbose`로 배포판을 확인한다.
2. `M-x eam-host-check`에서 SSH 별칭, `user@host` 또는 `/ssh:user@host#2222:/project/`를 입력한다. 실행 파일이 없으면 설치를 제안한다. 동의하면 전송, 설치, 관리 데몬 시작, 프로토콜 확인까지 진행한다. `M-x eam-host-new`로 시작한 경우에는 원래 세션 생성도 이어서 진행한다.
3. `M-x eam-host-sessions`에서 설치되지 않은 머신은 `missing · i install`로 표시한다. 해당 행에서 `i`를 눌러 설치하거나 업데이트한다. 목록을 새로 고치는 것만으로 설치하지 않는다.

직접 설치하거나 업데이트할 때는 `M-x eam-host-install`을 사용한다. 업데이트는 관리 데몬만 교체하며 실행 중인 CLI를 재시작하지 않는다. 기본 실행 경로는 `~/.local/bin/eam-runtime`이다. 사용자 지정 `:runtime`도 파일 이름이 `eam-runtime`이어야 한다. 관리자 권한이나 SSH 설정 변경은 필요 없다.

- **기본 설치**는 로컬 패키지의 Cargo manifest·lock, Rust 소스와 웹 리소스를 압축해 SSH 표준 입력으로 보낸다. macOS에서는 Xcode Command Line Tools로 설치된 SDK 호환성을 확인한다. 원격에서 SHA-256을 검사하고 `cargo build --release --locked`를 실행한다. 로컬에 tar, 원격에 Bash, tar/gzip, mktemp, awk, sha256sum 또는 shasum, Rust/Cargo와 C 컴파일러가 필요하다. 의존성이 캐시에 없으면 원격에서 Cargo 레지스트리에 접근할 수 있어야 한다. 프로젝트 작업 파일, 세션 기록, 인증 파일은 전송하지 않는다.
- **빌드 도구가 없는 머신**은 `C-u M-x eam-host-install`로 대상 OS·CPU용 신뢰할 수 있는 로컬 `.run`을 선택한다. `eam-hosts`에 `:installer "/path/to/linux.run"`을 지정하면 해당 머신은 처음부터 이 파일을 사용한다. 체크섬은 전송 오류를 검사하며 배포자의 신원을 증명하지 않는다.
- `eam-host-auto-install` 기본값은 `ask`다. 신뢰하는 대상에만 접속하는 환경에서 `t`로 지정하면 확인 없이 설치하고, `nil`이면 명시적으로만 설치한다. 인증 실패, 호환성 오류, 시간 초과에는 자동 설치나 요청 재전송을 하지 않는다. 설치 제한은 `eam-host-install-timeout`으로 조정한다(기본 600초). `C-g`나 시간 초과로 연결이 끊겼다면 원격 결과가 불확실하므로 재시도 전에 상태를 확인한다.

### 단일 파일 설치기 만들기와 수동 설치

설치 파일은 Bash 스크립트 뒤에 압축한 runtime을 붙인 **단일 self-extracting `.run` 파일**이다. 대상 머신에는 저장소·Rust·Python이 필요 없다. Linux와 WSL2는 OS/CPU 및 런타임 라이브러리가 호환되면 같은 파일을 사용한다. WSL2에서는 배포판 내부에서 설치한다.

먼저 대상과 호환되는 **macOS 또는 Linux 빌드 환경**에서 Python 3, Rust/Cargo, C 빌드 도구로 생성한다:

```sh
python3 eam/scripts/build-host-installer.py
```

결과는 `eam/var/installers/eam-host-<linux 또는 darwin>-<arch>-<hash>.run`이다. 이미 빌드한 대상 바이너리가 있으면 `--binary /path/to/eam-runtime`을 지정한다. macOS에서 기본 빌드하면 macOS용 파일이 생성되므로 Linux/WSL2에는 사용할 수 없다. x86_64와 aarch64 파일도 서로 구분한다. Linux 배포판의 libc 등 동적 라이브러리 호환성은 별도로 맞춰야 하며, 모든 배포판에 통용되는 정적 바이너리를 생성하는 기능은 아니다.

이 파일 하나를 각 머신에 복사한 뒤 **일반 사용자**로 실행한다:

```sh
bash eam-host-<linux 또는 darwin>-<arch>-<hash>.run
~/.local/bin/eam-runtime host-daemon status
```

실제 생성된 파일명으로 바꾼다. 대상에는 Bash, gzip, awk, tail, mktemp, chmod와 sha256sum 또는 shasum이 필요하다. 설치기는 OS/CPU와 내장 SHA-256을 검사하고 사용자 디렉터리에 설치한 뒤 관리 데몬을 시작한다. 체크섬은 파일 손상 검사이며 배포자 서명을 대신하지 않는다. sudo·네트워크 다운로드·셸 설정 변경은 수행하지 않는다. `~/.local/bin`이 PATH에 없다면 위처럼 절대 경로를 사용한다.

| 항목 | 기본 경로 |
|---|---|
| 실행 명령 | `~/.local/bin/eam-runtime` |
| 버전별 바이너리·제거 스크립트 | `~/.local/share/eam-host` |
| 세션 기록 | `~/.eam/persistent` |

`--prefix PATH`, `--bin-dir PATH`, `--root PATH`로 설치 위치·명령 위치·세션 저장 루트를 지정할 수 있다. `--no-start`는 설치 후 데몬을 시작하지 않는다. 커스텀 루트는 Emacs의 `:root` 및 직접 실행하는 명령에도 지정한다. 기존 설치의 루트와 명령 위치는 재설치 시 유지하며, 다른 경로로 바꾸려면 먼저 제거한다. 기존의 무관한 실행 파일을 덮어쓰지 않는다.

업데이트는 새 `.run` 파일을 같은 prefix에 실행한다. 관리 데몬은 교체하고 실행 중인 CLI는 유지한다. 기존 세션의 callback 실행 경로를 보존하기 위해 이전 버전 바이너리는 제거할 때까지 남겨 둔다.

제거는 다음 중 하나로 실행한다:

```sh
~/.local/share/eam-host/uninstall.sh
# 또는 원래 설치 파일로:
bash eam-host-<linux 또는 darwin>-<arch>-<hash>.run --uninstall
```

커스텀 prefix는 `.run --uninstall --prefix PATH`로 지정한다. 제거기는 관리 데몬을 종료하지만 CLI 세션·attach·다른 관리 데몬 등이 설치된 runtime을 사용 중이면 제거를 거부한다. 해당 세션을 명시적으로 종료하고 다시 실행한다. 정상 제거 후에도 세션 기록과 provider 로그인·대화 기록은 보존한다. 동시 재설치와의 충돌 방지를 위해 prefix의 잠금 파일 두 개는 남는다. systemd 등록, sshd 설치, WSL 부팅·네트워크 설정은 이 설치기의 범위에 포함하지 않는다.

각 머신에서 사용할 CLI를 설치하고 로그인한다. 프로젝트 디렉터리도 미리 만든다. WSL에서는 Windows용 실행 파일이 아닌 Linux용 CLI를 사용한다. 로그인·대화 기록·프로젝트는 해당 Linux 환경에 남는다.

로컬 터미널에서 `ssh linux-dev`와 `ssh wsl-dev`가 가능하도록 기존 SSH 설정을 준비한다. 초기 호스트 키 확인과 인증은 직접 완료한다. eam은 `BatchMode=yes`를 사용하므로 백그라운드 조회에서 비밀번호나 MFA 입력을 기다리지 않는다. SSH 별칭으로 포트·키·점프 호스트를 설정할 수 있다.

WSL 내부 sshd로 직접 접속할 때는 `wsl:` 접두어를 생략한다. WSL 네트워크 모드, 방화벽, sshd 시작 정책에 따라 실제 접속 경로가 달라진다. eam은 이 설정을 자동 변경하지 않는다. Windows 절전·재부팅이나 WSL 종료 시 실행 프로세스를 유지할 수는 없다.

### 관리 데몬 직접 실행

원격 머신마다 세션 저장 루트별로 관리 데몬 하나가 실행된다. 외부 TCP 포트를 열지 않고 사용자 전용 Unix socket으로 요청을 받는다. SSH/TRAMP에서 실행하는 `eam-runtime host ACTION`은 JSON 요청을 이 소켓으로 전달하는 클라이언트다. 데몬이 없으면 시작하고, 이미 실행 중이면 재사용한다. Emacs UI는 SSH 클라이언트를 사용한다. TRAMP의 단일 hop `/ssh:` 경로를 입력하거나 현재 TRAMP 버퍼의 경로를 기본값으로 가져올 수 있다. TRAMP 연결 자체를 터미널 전송으로 사용하지는 않는다.

```text
Emacs / SSH 또는 향후 TRAMP 호출
    → eam-runtime host ACTION          일회성 JSON 클라이언트
    → 머신의 관리 데몬                 요청 처리·버전·동시성 관리
    → 세션별 PTY 데몬                  CLI 생명주기 유지
```

다음 명령은 macOS, Linux 또는 WSL 내부에서 실행한다. 인자를 생략한 저장 루트는 `~/.eam/persistent`다.

```sh
eam-runtime host-daemon start
eam-runtime host-daemon status
eam-runtime host-daemon stop
```

`start`는 백그라운드에서 시작하거나 기존 데몬을 재사용한다. `status`는 시작하지 않고 상태를 조회한다. `stop`은 진행 중인 요청을 마무리하고 **관리 데몬만 종료**한다. CLI 세션은 유지되며 다음 `host` 요청에서 새 관리 데몬이 기존 세션을 조회한다. `host-daemon run /absolute/session/root`는 서비스 관리 도구를 위한 foreground 실행이다. systemd 등록이나 부팅 시 자동 시작은 이 구현에 포함하지 않는다.

원격 Emacs 없이 다음과 같이 확인할 수 있다. `root`를 생략하면 기본 루트를 사용한다.

```sh
eam-runtime host probe <<'JSON'
{}
JSON

eam-runtime host list <<'JSON'
{}
JSON

eam-runtime host start <<'JSON'
{"request_id":"0123456789abcdef0123456789abcdef","provider":"Codex","directory":"/home/me/project","executable":"/home/me/.local/bin/codex","name":"remote-test"}
JSON
```

실제 프로젝트·CLI 경로로 바꾼다. 새 세션마다 새 32자리 hexadecimal `request_id`를 사용하고, 결과가 불확실한 동일 생성 요청을 재시도할 때만 같은 ID와 인자를 유지한다. 응답의 `result.session`이 세션 경로다. 대화형 터미널에서 `eam-runtime host-attach SESSION_PATH`로 연결할 수 있다. 종료는 `host stop`에 `{"session":"SESSION_PATH"}`를 전달한다. 대화 재개는 `host start`에 새 `request_id`와 `resume_session`을 전달한다. 커스텀 루트 사용 시 모든 `host` 요청에 같은 `root`를 명시한다.

데몬은 루트의 `.host-daemon.lock`으로 중복 실행을 막고 `.host-daemon.json`에 현재 instance·소켓 위치를 기록한다. PID 파일만으로 프로세스를 종료하거나 세션이 사라졌다고 판단하지 않는다. private directory와 instance 식별을 확인하며 요청은 64 KiB, 응답은 8 MiB, 동시 처리 연결은 8개로 제한한다. Emacs 클라이언트의 응답 제한은 별도로 1 MiB다. 처리 시간 제한은 요청별 45초이며, 초과한 생성 요청의 성공 여부는 같은 ID로 다시 확인한다.

각 관리 작업은 별도 worker 프로세스에서 실행한다. resume가 특정 provider 계정 경로를 사용하더라도 다른 요청의 실행 환경에 전파되지 않는다. 새로운 세션의 기본 PATH·환경은 관리 데몬 시작 시점의 환경이므로 원격 CLI 설정을 변경하면 관리 데몬을 stop/start한다. 세션별 PTY 데몬은 이 재시작과 독립적이다. runtime 업데이트도 관리 데몬 재시작 후 적용하며 기존 CLI를 자동 재시작하지 않는다.

기동 실패는 루트의 `.host-daemon.log`에서 확인한다. SIGKILL 후 남은 소켓 파일은 활성 상태의 근거로 사용하지 않는다. 새 관리 데몬은 새 runtime 디렉터리를 사용하며 이전 임시 runtime 디렉터리는 자동으로 재사용하지 않는다. 실제 머신 재부팅·WSL 종료로 사라진 CLI는 저장된 대화로 명시적으로 resume해야 한다.

### 설정과 명령

**`eam-hosts` 사전 등록은 필요 없다.** `(require 'eam-host)` 후 다음처럼 사용한다:

1. `M-x eam-host-new`에서 `linux-dev`, `me@linux-dev` 또는 `/ssh:me@linux-dev:/srv/project/`를 입력한다.
2. provider와 작업 디렉터리를 선택한다. 디렉터리는 접속 사용자에게 권한이 있는 임의의 경로이며 `~/`도 허용한다. TRAMP 경로의 프로젝트는 입력 기본값일 뿐 제한이 아니다.
3. `M-x eam-host-sessions`로 현재 알려진 모든 머신의 EAM 세션을 프로젝트 구분 없이 조회한다. 첫 실행에는 접속 대상을 묻고, `C-u M-x eam-host-sessions`로 다른 머신을 추가한다.

TRAMP SSH 버퍼에서 실행하면 현재 원격 경로가 대상 입력 기본값이다. `/ssh:me@host#2222:/path/` 포트 표기도 지원한다. multi-hop은 SSH 설정의 ProxyJump 별칭을 사용한다. ad-hoc 대상은 현재 Emacs의 메모리에만 보관하고 설정 파일에는 쓰지 않는다. Emacs를 다시 시작한 뒤 같은 대상을 입력하면 원격에 남아 있는 EAM 세션을 다시 조회할 수 있다. EAM 밖에서 만든 세션은 포함하지 않는다.

표준 설치기의 `~/.local/bin/eam-runtime`을 기본으로 찾는다. 사용자별 CLI 인증과 SSH 접근 준비는 여전히 필요하다. SSH 전송은 기존처럼 BatchMode이므로 최초 호스트 확인과 인증을 터미널에서 먼저 완료한다.

자주 쓰는 머신의 별칭이나 커스텀 설치·CLI 경로를 고정하고 싶을 때만 아래 설정을 사용한다. `:runtime`은 절대 경로 또는 원격 홈 기준 `~/` 경로이며 생략할 수 있다. `:directory`는 생성 시 입력 기본값이다. `:root`는 세션 **기록 저장 위치**이며 작업 디렉터리의 허용 범위를 제한하지 않는다. `:port`는 문자열(예: `"2222"`)로 지정한다.

```elisp
(require 'eam-host)
(setq eam-hosts
      '(("mac" :ssh "mac-studio" :directory "/Users/me/project")
        ("windows" :ssh "me@win-pc" :windows t :directory "C:/src/project")
        ("ubuntu" :ssh "me@win-pc" :wsl "Ubuntu-24.04"
         :directory "/home/me/project")
        ("linux" :ssh "linux-dev"
         :runtime "/home/me/.local/bin/eam-runtime"
         :directory "/home/me/projects/app"
         :claude "/home/me/.local/bin/claude")
        ("windows-wsl" :ssh "wsl-dev"
         :runtime "/home/me/.local/bin/eam-runtime"
         :directory "/home/me/projects/app"
         :codex "/home/me/.local/bin/codex")))
```

macOS·Linux·WSL2에서 `:claude`와 `:codex`를 생략하면 **원격 비대화형 SSH 환경의 PATH**에서 찾는다. 대화형 셸에서만 PATH가 설정되는 설치는 절대 경로를 지정한다. 머신별 `:root` 기본값은 `~/.eam/persistent`이며 개인 소유의 0700 디렉터리여야 한다. 표시 이름은 머신별로 고유하게 지정한다.

- `M-x eam-host-install`: 원격 설치·업데이트 및 기동 검증. 접두 인수로 로컬 설치기 선택.
- `M-x eam-host-check`: SSH와 runtime 프로토콜 확인. CLI를 시작하지 않는다.
- `M-x eam-host-new`: 머신·provider·프로젝트를 선택해 생성하고 터미널을 연결한다.
- `M-x eam-host-sessions`: 설정 및 현재 Emacs에서 입력한 머신들을 한 목록에 표시. `C-u`로 머신 추가. `g` 갱신, `n` 생성, `RET` 연결/재개, `r` 대화 재개, `k` 종료.
- `M-x eam-host-attach`: 선택한 실행 중 세션에 연결한다. 프로세스를 재시작하지 않는다.
- `M-x eam-host-resume`: 선택한 종료/중단 세션의 provider·프로젝트·계정 경로·대화 ID로 새 프로세스를 실행한다. 대화 ID가 기록되기 전에 종료됐다면 재개를 거부한다.
- `M-x eam-host-stop`: 머신과 세션을 확인한 뒤 CLI를 종료한다. 기록은 남긴다.
- `C-c a d` / `eam-detach`: 화면 연결을 닫고 원격 CLI를 유지한다.
- `M-x eam-host-retry-start`: 응답 유실·timeout·C-g 이후 마지막 생성 요청을 **같은 요청 ID**로 재조회/재시도한다. 목록에서도 생성 결과를 확인할 수 있다.

목록은 머신별로 결과를 반영한다. 연결 실패 시 기존 행은 `unreachable (cached)`와 마지막 성공 조회 시각을 표시한다. 연결 실패를 세션 종료로 판단하지 않으며, 행 실행 시 상태를 다시 확인한다. 실행 중이고 다른 클라이언트가 연결된 세션은 강제로 빼앗지 않는다. 최초 버전은 수동 `g` 갱신이며 로컬 세션 목록(`eam-sessions`)과 원격 머신 목록은 별도 화면이다.

### 초기 지원 범위와 검증

원격 터미널 입력, 초안 붙여넣기, resize, detach/attach, 종료 및 저장 대화 resume를 대상으로 한다. 원격 history·usage·알림 통합, 노트, worktree, 로컬 Emacs 외부 편집기 연동은 아직 제공하지 않는다. 원격 CLI의 외부 편집기는 원격 환경의 EDITOR/VISUAL 설정을 사용한다. 기존 로컬 세션용 history/quit 명령 대신 원격 목록과 `eam-host-stop`을 사용한다. PTY 재생 한도는 기존 데몬과 같으며 전체 화면 복원을 보장하지 않는다.

생성 요청 ID별로 원격 기록과 잠금을 유지한다. 동일 요청의 재시도는 같은 세션을 반환하며 다른 인자로 같은 ID를 재사용하면 거부한다. daemon 시작 도중 불완전한 기록이 남으면 자동으로 다른 CLI를 실행하지 않는다. 일반 터미널 입력은 자동 재전송하지 않는다. 물리적 네트워크 단절 후 원격 sshd가 기존 연결 종료를 감지하기 전에는 attach 잠금이 유지될 수 있다. 재접속은 이 잠금을 강제로 해제하지 않으며, 실제 환경에서 sshd의 연결 단절 감지 정책도 검증한다.

로컬 macOS에서 가짜 CLI·가짜 SSH 전송 및 실제 PTY/Ghostel로 검증한다:

```sh
cargo build --locked --manifest-path eam/native/Cargo.toml --bins --examples
python3 eam/tests/host-test.py
python3 eam/tests/host-daemon-test.py
python3 eam/tests/host-install-test.py
EAM_NATIVE_BIN="$PWD/eam/native/target/debug/eam-runtime" \
  emacs --batch -Q -L eam/lisp -l eam/tests/host-test.el \
  -f ert-run-tests-batch-and-exit
```

실제 SSH 인증과 네트워크 단절에 대한 검증은 별도다. macOS·Windows(네이티브 또는 WSL2)·Linux 머신별로 다음을 확인한다.

1. `eam-host-check` → 생성 → 통합 목록에 서로 다른 머신으로 표시.
2. 한글 입력·승인 키·창 크기 변경.
3. detach 및 로컬 Emacs 종료 후 재접속 시 동일 CLI 프로세스 유지.
4. 실제 대화를 한 번 진행한 뒤 CLI 종료 → 해당 행에서 같은 대화 resume.
5. 한 머신의 SSH 연결 실패 중에도 다른 머신의 조회·연결 정상 동작.
6. SSH 연결 강제 종료 후 재접속과 생성 응답 유실 시 중복 CLI 없음.

## 실행

Emacs에서 자동으로 시작하려면 EAM의 `use-package` `:config`에 다음을 추가한다:

```elisp
(require 'eam-remote)
(eam-remote-mode 1)
```

이 설정을 로드하면 Tailscale CLI에서 자신의 HTTPS 주소를 조회하고 서버를 시작한다. 같은 주소·인증 계정·세션 경로·탐색 루트의 서버가 있으면 재사용한다. 다른 설정의 서버가 포트를 사용하면 상태 메시지를 남긴다. Emacs 종료·모드 해제는 실행 중인 서버를 종료하지 않는다. native 빌드가 필요하면 완료를 기다렸다가 시작한다. 일반 `require`나 batch 패키지 검사만으로 서버를 시작하지 않는다.

기본 인증은 Tailscale이다. PC 기기의 소유 계정을 조회해 그 계정만 허용하므로 모바일에서는 같은 계정으로 Tailscale에 연결하고 주소를 열면 된다. 별도 토큰 입력이나 로그인 쿠키가 필요 없다. 다른 계정·신원 없는 요청·기존 토큰은 거부한다. 소유 계정을 조회할 수 없거나 태그 기기이면 자동 시작을 중단하며 토큰 인증으로 자동 전환하지 않는다.

`M-x eam-remote-info`에서 주소·허용 계정·로그 위치를 확인한다. Tailscale이 아직 연결되지 않았다면 연결 후 `M-x eam-remote-start`를 실행한다. 자동 재시작 감시자는 아니므로 서버를 별도로 종료한 경우에도 이 명령으로 다시 시작한다.

`M-x eam-remote-restart`는 인증과 설정을 확인한 기존 서버에 정상 종료를 요청하고 새 서버를 시작한다. 웹 연결의 제어권을 원래 Emacs로 반환하고 CLI 프로세스는 유지한다. 브라우저는 재시작 후 새로고침한다. 다른 설정이나 계정의 서버는 자동 종료하지 않는다.

`eam-remote-origin`의 기본값 nil은 주소 자동 조회다. 로컬만 사용하려면 `eam-remote-auth`를 `token`으로 설정하고 `eam-remote-origin`을 `http://127.0.0.1:8765`처럼 지정한다. `eam-remote-port`, `eam-remote-browse-root`, `eam-remote-tailscale-executable`을 설정할 수 있다. 세션 경로는 Emacs의 `eam-directory/persistent`를 사용한다. 아래의 Tailscale Serve 연결은 최초 한 번 별도로 설정해야 한다.

### 직접 실행

저장소 루트에서 빌드하고 실행한다. 설치 패키지 사용자는 `M-x eam-native-build`로 만든 캐시의 `eam-runtime`으로 같은 `serve` 명령을 실행할 수 있다.

```sh
cargo build --release --locked --manifest-path eam/native/Cargo.toml
eam/native/target/release/eam-runtime serve
```

기본 주소는 `http://127.0.0.1:8765`다. 터미널에 출력된 접속 토큰으로 로그인한다. `EAM_WEB_TOKEN` 환경 변수로 고정 토큰을 지정할 수 있다. 허용 문자는 영문·숫자·밑줄·하이픈이다.

`--token-file /path/to/token`은 토큰을 생성·보관하고 다음 실행에서 재사용한다. 부모 디렉터리는 미리 만들어야 한다. 저장된 토큰과 `EAM_WEB_TOKEN`이 다르면 오류로 중단한다. Emacs의 명시적 token 모드만 이 옵션을 사용한다.

PC와 모바일을 같은 Tailscale 네트워크에 연결하고 PC에서 실행한다:

```sh
tailscale serve --bg http://127.0.0.1:8765
```

로컬 웹 서버를 Ctrl-C로 종료한 다음, Tailscale이 알려준 HTTPS 주소를 정확히 지정해 다시 실행한다:

```sh
eam/native/target/release/eam-runtime serve --origin https://YOUR-HOST.ts.net \
  --tailscale-user YOUR-LOGIN
```

브라우저에서도 이 HTTPS 주소로 접속한다. 서버는 loopback에만 바인딩하며 지정한 Host·Origin을 확인한다. `--tailscale-user`는 허용할 로그인 이름(예: 본인 이메일)을 정확히 지정한다. 이 모드는 `EAM_WEB_TOKEN`과 기존 쿠키를 인증에 사용하지 않는다. 명시적 token 모드의 쿠키만 HttpOnly·SameSite=Strict·HTTPS Secure를 사용한다. Tailscale Serve 설정은 웹 서버 재시작과 별개로 유지된다.

기본 세션 경로는 `~/.eam/persistent`, 탐색 루트는 홈 디렉터리다. `--sessions /path/to/eam/persistent`, `--browse-root /path/to/projects`, `--port 8765`로 변경한다. CLI는 서버의 PATH에서 찾고 PC의 기존 로그인을 사용한다. 웹 서버 실행에는 Python·npm이 필요하지 않다.

Tailscale Serve가 클라이언트의 신원 헤더를 제거한 뒤 넣어 주는 `Tailscale-User-Login`을 신뢰한다. 서버는 loopback에만 바인딩하고 같은 PC의 로컬 프로세스는 신뢰한다. Emacs의 상태 확인과 재시작도 로컬에서 이 헤더를 사용한다. 다른 프록시로 직접 공개하면 이 신뢰 조건이 성립하지 않는다. [Tailscale Serve 신원 헤더](https://tailscale.com/docs/features/tailscale-serve)

## 접속 주소 이름

기기 이름은 Tailscale 관리 화면에서 `eam`처럼 지정할 수 있다. 주소는 `eam.<tailnet>.ts.net`이 된다. tailnet DNS 이름은 임의 문자열 입력 대신 Tailscale이 무작위로 제안하는 이름 중 선택한다. [기기 이름](https://tailscale.com/docs/concepts/machine-names), [tailnet 이름](https://tailscale.com/docs/concepts/tailnet-name)을 참고한다.

Emacs 자동 시작은 매번 현재 주소를 조회하지만 실행 중 서버의 주소를 바꾸지는 않는다. 이름 변경 후에는 기존 웹 서버를 정상 종료하고 Tailscale Serve 설정을 확인한 뒤 `eam-remote-start`로 재시작한다. 직접 `serve`를 실행할 때는 `--origin`에 해당 주소를 전달해야 한다.

## 제어권 전환

1. Emacs에서 세션을 열어 둔 상태로 웹의 **조작권 가져오기**를 누른다. CLI는 유지하고 Emacs의 attach 연결만 해제한다.
2. 터미널에 입력하거나 보조 입력창의 **터미널에 넣기**로 붙여넣는다. 제출은 Enter로 구분한다. 승인은 CLI 화면에 따라 키로 응답한다.
3. **PC로 돌려주기**를 누르면 기존 Emacs 버퍼와 초안을 재사용해 연결한다. 탭 종료·연결 단절 감지 시에도 자동으로 반환한다. 조용한 네트워크 단절은 약 30초의 heartbeat 제한과 감지 주기만큼 시간이 걸릴 수 있다.

다른 웹 연결로 제어권을 넘길 때는 중간에 Emacs로 반환하지 않는다. 웹에서 새로 시작한 세션에는 이전 Emacs 연결이 없으므로 웹 해제 후 PC의 `eam-attach`로 연결한다. quick 세션은 먼저 `eam-persist`한다.

## 모바일 화면과 조작

스크롤바는 오른쪽 출력 영역 위에 겹쳐 표시하며 별도 열 너비를 차지하지 않는다. 터미널 화면은 현재 뷰포트 높이에 맞추고, 세션 목록과 폴더 목록만 내부에서 스크롤한다. 상단은 세션 이름과 연결 표시등·아이콘 버튼을 한 줄에 배치한다. 연결은 초록, 연결 끊김·연결 중·응답 지연은 빨강으로 표시한다. 표시등 옆에는 터미널 WebSocket 왕복 응답시간을 ms로 표시하고 연결이 끊기거나 지연되면 수치를 지운다. 아래 조작 키는 두 줄로 배치하며 C-c, C-d, S-tab, 네 방향 화살표와 Enter를 제공한다. 설명 문구와 세션 ID는 일반 화면에 표시하지 않는다. 키보드 표시·회전·전체화면 전환 시 터미널 크기를 다시 맞춘다.

- 터미널을 손가락으로 위아래로 쓸거나 **▲ / ▼** 버튼으로 출력 기록을 이동한다. **이중 ▼**는 맨 아래로 이동한다. 화살표 키는 CLI로 전달하는 입력이다.
- **버퍼 / 라이브** 토글로 입력 모드를 선택한다. 기본 버퍼 모드는 터미널을 짧게 탭·클릭하면 입력 모달이 열린다. 모드 전환만으로 키보드를 띄우지 않으며, 라이브 모드도 터미널을 눌러 직접 입력을 시작한다. 선택은 브라우저에 저장하고 전환해도 버퍼 초안은 유지한다. 스와이프·드래그는 모달을 열지 않는다. 현재 커서가 있는 줄(자동 줄바꿈 포함) 또는 인식된 여러 줄 입력 영역을 눌렀을 때만 입력을 시작하고 이전 입력·출력 클릭은 무시한다. PTY에는 입력칸 의미 정보가 없으므로 인식할 수 없는 화면에서는 커서 줄만 사용한다. **터미널에 넣기**는 붙여넣고 모달을 닫으며, **Enter**로 별도 실행한다. 닫기·Esc로 닫으면 초안은 남는다.
- 상단 아이콘으로 **테마 전환**, **전체화면**, **연결 해제**, **재연결**, **세션 목록**을 조작한다. 라이트·다크 모드 선택은 브라우저에 저장하며 터미널에도 적용한다. ANSI 16색 팔레트도 전환하며 최소 글자 대비를 밝은 테마 7:1, 어두운 테마 4.5:1로 보정한다. CLI의 고정 RGB·256색도 렌더러의 대비 보정 대상이다. 일반 UI 텍스트와 터미널은 공통 13px 기준을 사용한다. 연결 해제는 현재 화면에 남고, 목록 버튼은 제어권을 반환한 뒤 목록으로 이동한다. **전체화면**으로 진입·해제한다. 브라우저가 해당 API를 지원해야 한다.
- 연결이 끊기면 **재연결**이 나타난다. 같은 세션의 조작권을 다시 가져오며 작성 중인 초안은 유지한다. CLI가 이미 종료되었으면 목록으로 돌아가 다른 세션을 선택한다.

브라우저는 최대 10,000줄의 로컬 스크롤 기록을 보관한다. CLI가 대체 화면을 쓰거나 출력을 지우는 경우 과거 화면 전체를 재구성하지는 않는다. 재연결 시에는 데몬의 제한된 PTY 재생을 사용하며 이전 브라우저 스크롤 위치까지 복구하지 않는다.

## 구조와 한계

```text
브라우저의 xterm.js
    ↕ HTTPS / WebSocket (Tailscale Serve)
eam-runtime serve — HTTP·인증·폴더·세션 관리·제어권 전환
    ↕ Unix socket / attach.lock
세션별 eam-runtime daemon — PTY와 CLI 프로세스 유지
```

웹 서버와 데몬은 같은 Rust 실행 파일을 사용하지만 별도 프로세스다. Axum/Tokio 서버가 기존 manager 함수를 호출하고 PTY의 바이트를 WebSocket으로 전달한다. 화면·xterm.js 파일은 바이너리에 포함된다. Emacs endpoint의 세션 경로·PID·attachment token을 확인한 뒤 해당 표시 연결만 해제한다. 잠금으로 동시 입력을 차단하고 출력 ACK로 느린 브라우저의 버퍼 증가를 제한한다.

정상 종료(SIGTERM·Ctrl-C)는 연결을 해제하고 Emacs에 반환한다. 반환 대상은 서버 메모리에 있으므로 SIGKILL·PC 전원 종료 뒤 자동 반환은 보장하지 않는다. 이 경우 PC에서 `eam-attach`한다. 자동 반환에는 기존 Emacs와 제어 소켓이 살아 있어야 한다.

PTY 재생은 최대 5MiB의 출력이며 완전한 화면 snapshot이 아니다. CLI가 Emacs 외부 편집기를 여는 동작까지 모바일 UI로 대체하지 않는다. 브라우저 구현이 네이티브 앱보다 빠르다는 성능 비교는 수행하지 않았다.

## 검증

```sh
cargo build --locked --manifest-path eam/native/Cargo.toml --bins --examples
cargo test --locked --manifest-path eam/native/Cargo.toml -- --test-threads=1
python3 -m venv eam/var/remote-web-venv
eam/var/remote-web-venv/bin/pip install aiohttp==3.13.3
eam/var/remote-web-venv/bin/python eam/tests/remote-web-test.py
python3 eam/tests/remote-start-test.py
EAM_WEB_AUTH=tailscale python3 eam/tests/remote-start-test.py
eam/var/remote-web-venv/bin/python eam/tests/remote-auth-test.py
EAM_WEB_SHUTDOWN=http eam/var/remote-web-venv/bin/python eam/tests/remote-web-test.py
EAM_WEB_BROWSER_TEST=1 EAM_WEB_LAYOUT_TEST=1 eam/var/remote-web-venv/bin/python eam/tests/remote-web-test.py
```

Python은 통합 테스트 클라이언트에만 필요하다. 테스트는 별도 임시 세션과 Emacs 소켓을 사용해 인증·경로 제한·한글·크기 변경·승인 입력·대량 출력·제어권 전환·연결 단절·정상 종료 시 CLI PID 보존을 확인한다. macOS의 `/Applications/Emacs.app`을 사용한다. `EAM_WEB_BROWSER_TEST=1`을 추가하면 agent-browser를 통한 실제 웹 버튼 왕복도 검사한다. 프로토타입은 `experiments/remote-web/`에 참고용으로 보관한다.

터치 스크롤은 프레임 단위로 이동을 모아 처리하고 손을 떼면 감속하며 이어진다. 새 터치나 스크롤 버튼은 관성을 중단한다. 라이브 모드에서는 CLI의 커서 숨김 설정과 별도로 현재 커서 위치를 가는 세로선으로 표시한다.

앱 복귀·네트워크 복구 시 기존 WebSocket에 ping을 보내 4초 안에 응답하는지 확인한다. 응답이 없으면 연결을 닫고 같은 세션으로 자동 재연결한다. 앱 복귀 시 이미 끊어진 연결도 자동 복구하며 실패하면 최대 3회 간격을 두고 재시도한다. 직접 연결 해제나 목록 이동을 선택하면 자동 재연결하지 않는다. 키보드로 가용 높이가 줄면 상단 테마·전체화면 버튼을 숨기고 현재 입력 위치를 보이게 맞춘다. 여러 줄 입력은 현재 커서 위아래의 테두리와 내부 프롬프트(❯, ›, >)가 확인되는 경우에만 전체 내부 영역을 허용한다. 인식할 수 없는 CLI 화면은 커서 줄 판별로 유지한다.

출력 선택·복사 버튼은 현재 브라우저에 남아 있는 터미널 기록의 텍스트 스냅샷을 읽기 전용 창으로 연다. 길게 눌러 선택하거나 선택 복사·전체 복사를 사용할 수 있다. ANSI 색상은 제외하고 자동 줄바꿈은 이어 붙인다. 초안은 저장하지 않는다.

브라우저 회귀 테스트는 대량 출력 수신 바이트, xterm 쓰기 콜백까지의 누적 시간, 프레임 간격의 95백분위 및 최대값, WebSocket ready까지의 시간과 takeover 시작부터 초기 ready 메시지 처리까지의 연결 시간을 출력한다. 쓰기 시간은 비동기 큐 대기가 포함되어 CPU 시간과 같지 않으며, 테스트 PC의 수치는 휴대폰이나 Tailscale 왕복 시간을 대표하지 않는다. 커서 위치와 크기 측정은 프레임당 한 번으로 묶는다.

2026-09-19 로컬 headless Chromium 측정: 약 1.34MB burst 수신 중 프레임 간격 p95 16.7ms, 최대 16.8ms. 같은 기록 재연결 시 takeover 요청 시작부터 초기 ready 메시지 처리까지 12.4ms, 재수신량 약 1.34MB. ready는 재생 시작 전에 전달되므로 이 수치는 전체 화면 복원 시간이 아니다(기존 진단 필드명 restoreMs). 실제 Android·Tailscale 환경 수치도 아니며 화면 표시 지연과 네트워크 전송량을 함께 확인해야 한다. 현재 측정만으로 snapshot 프로토콜 변경의 필요성이 입증되지는 않았다.

웹 터미널 접속 후 첫 크기 동기화에서는 PTY 행 수를 잠깐 한 줄 바꾼 뒤 100ms 후 원래 크기로 복구한다. 같은 크기로 재접속하거나 5MiB 재생 한도를 넘긴 세션에서도 CLI에 화면 재그리기를 요청하기 위한 처리다. CLI 프로세스와 입력은 유지되며, 오래된 스크롤백을 복원하는 기능은 아니다. 크기 변경에 반응하지 않는 프로그램의 화면 복원까지 보장하지는 않는다.

웹 attach 중에는 세션 목록에 `remote` 상태가 표시된다. 서버가 가진 `remote.lock` 잠금과 실제 attach 수를 함께 확인하므로 연결 해제나 서버 종료 후 남은 파일만으로 remote로 표시하지 않는다.

macOS에서는 로컬·웹 attach마다 `caffeinate -d -i`로 자동 화면/시스템 유휴 잠자기를 막고 detach 시 해당 assertion을 해제한다. attach가 여러 개면 마지막 연결이 끝날 때까지 유지된다. 웹 연결은 Emacs 종료와 무관하게 유지하며, assertion 소유 프로세스가 종료되어도 자동 해제된다. Emacs 카페인 모드 표시도 5초 간격으로 연결 상태를 따르고, 직접 켠 모드는 마지막 detach 후에도 유지한다. macOS 이외에서는 자동 assertion을 생성하지 않는다.

요청 작성 모달은 현재 커서의 입력 영역에서 인식한 CLI 텍스트를 미리 채운다. `❯`, `›`, `>` 프롬프트와 테두리는 제외하고 자동 줄바꿈·인식 가능한 여러 줄 입력을 가져온다. 남아 있는 모달 초안은 덮어쓰지 않으며 가져오기 아이콘으로 다시 읽을 수 있다. 입력 반영은 현재 커서 양쪽의 기존 텍스트를 Backspace/Delete로 지운 뒤 수정본을 붙여넣고, Enter는 별도로 누른다. 모달 작성 중 CLI 입력이 바뀌면 반영을 막고 다시 가져오도록 안내한다. PTY 화면에 전체 내용이 없는 접힌 붙여넣기 표시는 가져오지 않는다. CLI별 입력칸을 의미적으로 읽는 API가 아니므로 인식되지 않는 화면에서는 기존 붙여넣기 방식으로 동작한다.
