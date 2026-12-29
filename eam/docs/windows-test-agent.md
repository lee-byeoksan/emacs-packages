# Windows AI 에이전트 작업 지시서 — EAM 원격 테스트 머신 준비

이 문서를 받은 에이전트는 **현재 Windows PC**를 Mac의 Emacs AI Manager(EAM)가 SSH로 사용할 수 있게 준비하라. 실행 가능한 단계는 직접 수행하고, 사용자만 할 수 있는 로그인이나 승인 작업이 남으면 마지막 보고서에 명시하라. 저장소를 복제할 필요는 없다.

**완료 목표**는 Mac에서 SSH 키로 Windows 일반 계정에 접속하고, 그 계정에서 Windows용 Codex와 Claude Code를 실행할 수 있는 상태다. **EAM은 설치하지 않는다.** 빈 머신에 데몬을 전송하고 처음 시작하는 과정 자체가 Mac 쪽 테스트 대상이다.

## 1. 시작 전에 확인할 사항

- Windows 11 x64 또는 ARM64를 대상으로 한다. Windows PowerShell에서 진행한다. WSL을 설치하거나 사용하지 않는다. 기존 WSL은 그대로 둔다.
- 사용자와 테스트 계정(권장 이름 `eamtest`), Mac에서 Windows로 접속할 때 보이는 **Mac의 IP 주소**, Mac의 **SSH 공개키 한 줄**과 SHA256 지문을 확인한다. 사설망 또는 기존 VPN을 사용한다.
- Mac 담당자가 공개키를 확인할 때는 예를 들어 `cat ~/.ssh/id_ed25519.pub`와 `ssh-keygen -lf ~/.ssh/id_ed25519.pub`를 사용한다. 실제 사용하는 키에 맞게 경로를 바꾼다. 개인키, 로그인 암호, 인증 토큰은 요청하거나 보고서에 넣지 않는다.
- 계정 생성, SSH 서버 설치·시작, 방화벽 변경, 공개키 등록은 사용자가 허용한 대상과 범위에서만 진행한다. 정보가 부족하면 해당 변경만 보류하고 나머지 점검은 계속한다.
- 기존 SSH 설정, 키, 방화벽 규칙, EAM 기록을 덮어쓰거나 삭제하지 않는다. 인터넷 포트 포워딩, 보안 정책 우회, 자동 로그인은 설정하지 않는다.

## 2. Windows 상태 점검

관리자 권한의 **64비트 Windows PowerShell**에서 실행한다. 관리자 권한이 없으면 가능한 항목만 점검하고 필요한 작업을 기록한다.

```powershell
Get-CimInstance Win32_OperatingSystem | Select-Object Caption, Version, BuildNumber
[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
Get-NetConnectionProfile | Select-Object InterfaceAlias, NetworkCategory
Get-NetIPAddress -AddressFamily IPv4 | Select-Object InterfaceAlias, IPAddress
Get-WindowsCapability -Online -Name 'OpenSSH.Server*' | Select-Object Name, State
Get-Service sshd, Schedule -ErrorAction SilentlyContinue
Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue |
    Select-Object Name, Enabled, Profile, Direction, Action
Get-ExecutionPolicy -List
```

Mac에서 도달 가능한 Windows IP를 고른다. VM이면 NAT 또는 브리지에 따라 주소가 달라지므로 실제 Mac 접속 전에는 연결 성공으로 기록하지 않는다. 작업 스케줄러 서비스가 중지됐거나 정책상 로컬 PowerShell 스크립트 실행이 차단되면 보고한다. 정책을 임의로 완화하지 않는다.

## 3. 일반 계정과 OpenSSH Server 준비

1. 기존에 지정된 일반 계정이 있으면 사용한다. 새 계정이 필요하면 사용자가 **설정 → 계정 → 다른 사용자**에서 로컬 표준 계정을 만들고 직접 암호를 설정하도록 안내한다. 관리자 그룹에 추가하지 않는다.
2. 해당 계정으로 Windows 데스크톱에 한 번 로그인해 프로필을 만든다. 이후에도 **Mac 테스트가 끝날 때까지 이 계정을 로그아웃하지 않는다.** EAM은 로그인한 사용자 권한으로 작업 스케줄러를 통해 데몬을 시작한다.
3. 관리자 PowerShell에서 OpenSSH Server가 없을 때만 아래 설치 명령을 실행한다. 재부팅이 필요하면 사용자에게 알리고 임의로 재부팅하지 않는다.

```powershell
Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
```

4. 설치 시 기본 인바운드 허용 규칙이 생성될 수 있다. **서비스 시작 전에** 새 규칙의 허용 범위를 확인한다. 아래 예시는 이번에 새로 설치한 전용 테스트 PC에서 기본 포트 22와 Private 네트워크를 쓸 때만 적용한다. 기존 서버가 있으면 설정을 유지하고 실제 포트와 접근 범위를 확인한다. 기존의 넓은 허용 규칙은 좁은 규칙을 추가해도 계속 유효하다.

```powershell
$macIP = Read-Host 'Mac source IPv4 address'
$ip = [System.Net.IPAddress]::Parse($macIP)
if ($ip.AddressFamily -ne 'InterNetwork') { throw 'Expected one IPv4 address' }
$rule = Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue
if ($rule) {
    Set-NetFirewallRule -Name $rule.Name -Profile Private -RemoteAddress $ip.IPAddressToString -Enabled True
} else {
    New-NetFirewallRule -Name 'EAM-Test-SSH' -DisplayName 'EAM test SSH from Mac' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 22 -Profile Private -RemoteAddress $ip.IPAddressToString
}
Start-Service sshd
```

공용 네트워크를 임의로 Private으로 바꾸지 않는다. 기존 VPN이나 관리형 방화벽을 사용한다면 해당 환경의 승인된 방식으로 Mac의 접속만 허용한다. 재부팅 검증이 필요하고 자동 시작 변경이 승인된 경우에만 `Set-Service -Name sshd -StartupType Automatic`을 실행한다.

5. 실행 상태와 Windows **서버 호스트 키 지문**을 확인한다. 이 지문은 Mac이 최초 연결 시 대조할 값이다. 사용자 공개키 지문과 구분한다.

```powershell
Get-Service sshd, Schedule
Get-NetTCPConnection -State Listen -OwningProcess (Get-Process sshd | Select-Object -ExpandProperty Id) |
    Select-Object LocalAddress, LocalPort
Get-ChildItem "$env:ProgramData\ssh\ssh_host_*_key.pub" | ForEach-Object {
    ssh-keygen.exe -lf $_.FullName
}
```

참고 자료는 [Microsoft의 OpenSSH Server 설치 가이드](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_install_firstuse)와 [OpenSSH 키 관리 가이드](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_keymanagement)다.

## 4. Mac의 공개키 등록

여기부터는 **테스트 계정의 일반 Windows PowerShell**에서 실행한다. `whoami`와 `$env:USERPROFILE`이 의도한 계정인지 먼저 확인한다. 관리자 계정이거나 기존 SSH 설정에서 키 파일 경로를 변경한 경우에는 이 절차를 중단하고 차이를 보고한다.

아래 코드는 한 줄짜리 Ed25519 공개키용이다. Mac 담당자가 별도로 확인해 준 지문과 일치할 때만 추가한다. 다른 키 형식은 담당자와 확인 후 Microsoft 가이드를 따른다.

```powershell
$ErrorActionPreference = 'Stop'
$key = (Read-Host 'Mac SSH public key').Trim()
if ($key -notmatch '^ssh-ed25519 ([A-Za-z0-9+/]+=*)(?:\s+.*)?$') { throw 'Invalid public key' }
$blob = $Matches[1]
$sha = [Security.Cryptography.SHA256]::Create()
try { $fp = 'SHA256:' + [Convert]::ToBase64String($sha.ComputeHash([Convert]::FromBase64String($blob))).TrimEnd('=') }
finally { $sha.Dispose() }
if ($fp -cne (Read-Host 'Expected SHA256 fingerprint from Mac').Trim()) { throw 'Fingerprint mismatch' }
$dir = Join-Path $env:USERPROFILE '.ssh'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$file = Join-Path $dir 'authorized_keys'
if (!(Test-Path -LiteralPath $file) -or !(Select-String -LiteralPath $file -SimpleMatch -CaseSensitive -Quiet -Pattern $blob)) {
    [IO.File]::AppendAllText($file, "`r`nssh-ed25519 $blob eam-test-mac`r`n", [Text.UTF8Encoding]::new($false))
}
icacls.exe $file
```

확인한 키가 이미 있으면 기존 제한 옵션을 유지한다. 다른 일반 사용자에게 키 파일 쓰기 권한이 있다면 로그인 테스트 전에 소유자와 권한을 점검한다. 권한 문제를 해결하려고 모든 사용자에게 접근 권한을 주지 않는다.

## 5. Windows 네이티브 CLI와 프로젝트 준비

테스트 계정의 일반 PowerShell에서 확인한다. EAM 설치에는 PowerShell 7이 필요하다. SSH에서 `pwsh.exe -NoProfile -Command Get-ExecutionPolicy`로 설치 스크립트 실행 가능 여부를 별도로 확인한다.

```powershell
whoami
$env:USERPROFILE
Get-Command git.exe, codex.exe, claude.exe, powershell.exe, pwsh.exe, Register-ScheduledTask -ErrorAction SilentlyContinue |
    Select-Object Name, Source
Get-ExecutionPolicy
Get-Service Schedule
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
Get-ScheduledTask -TaskName "EAM-Host-$sid" -ErrorAction SilentlyContinue
Test-Path (Join-Path $env:LOCALAPPDATA 'EAM\Host\current.txt')
```

- Git, Codex, Claude Code가 없으면 사용자 승인 범위에서 [Git for Windows](https://git-scm.com/download/win), [Codex Windows 안내](https://developers.openai.com/codex/windows/), [Claude Code 설치 안내](https://code.claude.com/docs/en/setup)를 따라 **Windows용**으로 설치한다. 새 PowerShell을 열어 다시 확인한다.
- EAM은 실제 **.exe**를 실행한다. `.cmd`나 `.ps1`만 발견되면 설치 위치에서 실제 실행 파일을 확인한다. npm 기반 Codex는 아래 검색도 사용한다. 여러 아키텍처가 나오면 OS와 맞는 경로를 고른다.
- 각 실행 파일을 절대 경로로 호출해 버전을 확인한다. 예를 들어 `& 'C:\실제경로\codex.exe' --version`을 사용한다. 테스트 계정에서 사용자가 직접 각 CLI의 로그인을 마치게 한다. 로그인 화면이나 인증 정보는 수집하지 않는다. 유료 요청을 임의로 전송하지 않는다.
- EAM 작업이나 설치 흔적이 이미 있으면 보존하고 최초 설치 테스트가 가능한지 보고한다. Windows 쪽에 .NET SDK, Rust, Emacs, Python을 설치할 필요는 없다.

```powershell
Get-ChildItem "$env:APPDATA\npm\node_modules\@openai\codex" -Filter codex.exe -File -Recurse -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty FullName
```

테스트 계정 홈 아래에 빈 Git 프로젝트를 준비한다. 기존 폴더가 있으면 내용을 유지하고 별도 이름을 선택한다.

```powershell
$project = Join-Path $env:USERPROFILE 'eam-test-project'
if (Test-Path -LiteralPath $project) { throw 'Choose a new project directory' }
git.exe init -- $project
if ($LASTEXITCODE -ne 0) { throw 'git init failed' }
git.exe -C $project status --short --branch
$project.Replace('\','/')
```

## 6. Mac 담당자에게 인계

아래 형식으로 결과를 전달한다. 실제 확인한 값만 쓰고 모르는 항목은 **미확인**으로 표시한다. 자격 증명, 전체 환경 변수, 전체 키 파일은 첨부하지 않는다.

```text
준비 상태 = Windows 준비 완료 / 일부 준비 / 차단
Windows 버전 및 CPU =
EAM 대상 = win-x64 또는 win-arm64
Windows 접속 주소 및 SSH 포트 =
SSH 사용자명 =
Windows 서버 호스트 키 종류 및 SHA256 지문 =
Mac 공개키 지문 일치 및 등록 여부 =
sshd 상태 및 방화벽 허용 범위 =
테스트 계정 데스크톱 로그인 유지 여부 =
작업 스케줄러 상태 및 PowerShell 실행 정책 =
Codex .exe 절대 경로 / 버전 / 로그인 상태 =
Claude .exe 절대 경로 / 버전 / 로그인 상태 =
Git 프로젝트 절대 경로(C:/... 형식) =
기존 EAM 설치 또는 예약 작업 유무 =
이번에 변경한 항목과 테스트 후 원복할 항목 =
Mac에서 접속 확인 여부 =
남은 작업 또는 오류 =
```

## 7. Mac에서 진행할 최종 확인

이 단계는 Mac 담당자에게 전달한다. Windows 에이전트는 Mac 접속을 직접 확인하지 못했다면 **Mac 검증 대기**로 남긴다.

1. Mac의 SSH 설정에 아래 별칭을 추가한다. 꺾쇠 부분은 실제 값으로 교체한다. 기존 별칭과 충돌하면 새 이름을 쓴다.
2. `ssh eam-win whoami`로 최초 접속한다. 표시된 호스트 키 지문이 Windows에서 전달받은 값과 일치할 때만 신뢰한다.
3. `ssh -o BatchMode=yes -T eam-win whoami`가 암호 입력 없이 테스트 계정을 출력해야 한다. `ssh -tt eam-win whoami`로 터미널 할당도 확인한다.
4. x64는 `M-x eam-host-check`에 `win:eam-win`을 입력한다. ARM64는 아래 설정을 기존 `eam-hosts`에 추가한 뒤 `M-x eam-host-check`에서 `eam-win-arm`을 선택한다. 필요한 경우 설정에 `:codex`와 `:claude`로 Windows .exe 경로를 지정한다.
5. 설치에 동의하고 `M-x eam-host-new`에서 보고받은 프로젝트로 시작한다. `eam-detach` 후 `M-x eam-host-sessions`에서 같은 세션에 다시 연결되는지 확인한다. 실제 CLI 테스트가 끝날 때까지 Windows 계정은 로그인 상태로 둔다.

```sshconfig
Host eam-win
    HostName <Windows 주소>
    Port <SSH 포트>
    User <테스트 계정>
    IdentityFile <Mac의 개인키 파일 경로>
    IdentitiesOnly yes
```

```elisp
(require 'eam-host)
(add-to-list 'eam-hosts
             '("eam-win-arm" :ssh "eam-win" :windows t :arch "win-arm64"))
```

테스트 후 원복은 사용자가 요청할 때 이번에 추가한 항목만 대상으로 한다. 기존 SSH 접근과 CLI 로그인, 프로젝트 및 세션 기록을 보존한다.
