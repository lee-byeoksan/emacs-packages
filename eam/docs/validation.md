# 검증 요약과 한계

2026-09-17 문서 정리 기준. 원시 로그·스크린샷·시험 JSON은 docs에서 제거했다. 과거 Git 이력에서 원본을 확인할 수 있다. 아래 과거 수치는 기존 보고서의 요약이며 이번 정리에서 재실행한 결과가 아니다.

## 현재 재현 경로

저장소 루트에서 실행한다. 기본 suite는 실제 AI 호출이나 새 GUI 없이 컴파일된 가짜 CLI·PTY·Unix socket·임시 Git 저장소를 사용한다.

```sh
mkdir -p eam/var/validation
bash eam/scripts/test-native.sh > eam/var/validation/native.log 2>&1
bash eam/scripts/test-native-package.sh > eam/var/validation/package.log 2>&1
```

최초 Cargo 빌드는 의존성 다운로드가 필요할 수 있다. 설치 검사는 임시 프로필의 tar 설치·첫 빌드·캐시 재사용·Python 없는 실행·삭제 후 데이터 보존을 검사한다. 개인 Emacs 설정은 수정하지 않는다.

가장 최근 기능 변경(현재 세션 history 직접 열기)의 소스 검사 결과는 Rust 단위 8개 + 통합 25개, Emacs ERT 81개 통과다. quick→persistent 전환, 같은 PID로 detach/reattach, 메모 보존, 대화 ID 불일치 거절, 선택창 없는 조회를 포함한다. 설치본 33개 통과 기록은 그보다 앞선 세션 관찰 기능 단계의 결과이며 최신 소스 전체 설치 검증으로 읽지 않는다.

## 무엇을 검증하는가

| 층 | 확인 범위 | 대신하지 못하는 것 |
|---|---|---|
| Rust/ERT 가짜 CLI | 프로토콜·수명·분할 바이트·버퍼 상한·undo·파일 보존·오류 정리 | 실제 provider UI·한도·구독 응답 |
| 실제 CLI PTY | 로그인된 CLI 입력·수정·재개·승인·모델 메뉴 동작 | GUI 프레임 지연·물리 IME |
| Computer Use GUI | 표시·창·합성 입력·스크롤 관찰 | 물리 키보드 조합 이벤트의 동일성 |
| 사용자 물리 입력 | 해당 시점의 직접 한글 입력·수정·배너 관찰 | 모든 버전·경로·장시간 안정성 |

과거 입력 조사에서는 합성 입력이 일반 text-mode/TextEdit에서도 다르게 전달되는 현상을 분리했다. 세션 선택에서 사용자는 Space만 안 들어가고 한글 입력·수정은 정상이라고 보고했다. 한글 완성 문자열을 batch로 삽입하는 검사와 IME 조합 검사는 별개다. live 헤더의 바이트 증가만으로 입력·스크롤 정상 여부를 판단하지 않는다.

## 보존한 과거 측정

초기 일반 버퍼 프로토타입(2026-09-08, macOS arm64, Emacs 30.1, 같은 프로세스에서 순차 측정):

| 세션 | 1,000배치 디스크 합 | 출력 문자 상한 합 | RSS KiB (100→1,000배치) |
|---|---:|---:|---:|
| 1 | 5,994,786 | 65,536 | 43,296→48,944 |
| 4 | 23,979,144 | 262,144 | 76,112→80,752 |
| 12 | 71,937,432 | 786,432 | 85,984→88,592 |

12세션에서 과거 조회를 세션당 1,000→5,000회로 늘렸을 때 RSS는 96,064→97,520KiB였다. 별도 3초 타이머 실험의 heartbeat는 298회, 최대 예상 간격 초과는 69.36ms였다. 동기 삽입 시간이나 출력 상한이 전체 메모리·GUI 지연 상한을 증명하지 않는다.

초기 Ghostel/PTY 반복 정리 시험(2026-09-09, Rust 전환 전)은 4세션×4초를 16회 실행했다. 정리+GC 후 footprint 첫 회 약 35.52MiB, 마지막 약 36.22MiB, 범위 약 35.52~38.53MiB였다. 남은 프로세스 객체 1개(편집기 서버), 세션·타이머 0개, 버퍼 6개를 확인했다. allocator·네이티브 할당 전체의 분해나 수일 무누수 증명은 아니다.

초기 native history 이전 Python reader는 실제 로컬 목록과 3개 페이지 조회 시 Claude 0.059초/추적 peak 약 1.2MB, Codex 3.249초/약 33.7MB였다. 200만 한글 문자 가짜 응답의 조회 버퍼 1/4/12개는 각각 65,536/262,144/786,432자로 제한됐다. 이 수치는 **현재 Rust 구현의 속도·RSS가 아니다**.

과거 1시간 PTY 스트림 검사에서는 디스크 해시·한글 입력·제한된 과거 페이지를 확인했지만 footprint 변동도 관찰했다. 초기 저장 실패 시험의 오류 주입과 제한된 HFS+ 이미지의 실제 ENOSPC 시험, 별도 Emacs SIGKILL 후 완료된 append 보존은 전원 장애 무손실을 증명하지 않는다. 현재 native의 선택적 raw 기록 실패 처리와 과거 기록 필수 프로토타입의 중단 정책도 같지 않다.

최근 세션 목록 합성 검사: 256세션/32그룹 10회 렌더 약 0.083초, 26,583자. 파일 조회·GUI redisplay·네트워크 비용을 제외한 버퍼 생성 수치다. Claude 스크롤의 GUI 실측과 수정 후 미검증 범위는 [별도 조사](claude-scroll-validation.md)에 남긴다.

## 실제 CLI 확인 이력

초기 Emacs 30.1/Ghostel 0.53.0, Claude 2.1.263 계열·Codex 0.153.4에서 작은 파일 수정·테스트·승인 거절 후 복구·모델 변경·저장 대화 재개·한글/여러 줄 외부 편집기 왕복을 관찰했다. Claude의 유한 goal 수행·해제도 확인했지만 장기 goal 재개·모든 CLI 명령의 지원으로 일반화하지 않는다. 실제 Claude 2.1.266/Codex 0.153.4 알림 검사에서 완료·승인 요청 알림을 수신했고 개인 설정 파일을 수정하지 않았다.

작업 중단과 CLI 종료는 다르며 강제 종료 뒤 자식 작업 잔존 반례가 있었다. [설계 결정](design-decisions.md)의 종료 경계를 따른다. 비텍스트 첨부·모든 provider 버전·인증 만료·한도 소진을 모두 검증했다고 주장하지 않는다. 실제 CLI가 자체 훅/직접 셸 뒤 모델 응답을 만들 수 있어, 앱이 추가 요청하지 않는 것과 전체 호출 0회도 구분한다.

현재 남은 것은 Rust 장기 메모리·실제 GUI IME/트랙패드 체감, Claude 환경 전달 수정의 전후 비교, 복잡한 TUI 재연결 복원 범위다. 실행 로그는 `var/`에 남기고 새로 확인한 결론만 이 문서 또는 해당 기능 문서에 갱신한다.

## SSH Linux·WSL2 세션 관리 — 2026-10-15

macOS 로컬 환경에서 `eam-host`의 생성·목록·attach·resume 경로를 검증했다. Rust 회귀 테스트 45개 통과. 앱·세션 목록·PTY·터미널 표시·host ERT 묶음은 64개 통과, GUI 전용 2개 skip이다. Emacs의 테스트용 함수 대체가 native-comp trampoline을 생성하지 않도록 `native-comp-enable-subr-trampolines`를 nil로 설정했다.

`tests/host-test.py`는 가짜 CLI와 실제 PTY로 동일 요청 재시도 시 PID 보존, 한글 왕복, 동시 attach 거부, SIGHUP 후 CLI 생존, 재접속, 종료 세션 목록, Claude/Codex resume 인자·계정 경로 보존을 확인한다. `tests/host-test.el`은 SSH 명령 quoting, timeout, 머신별 부분 결과·오래된 응답 무시, 상태 미확인 시 resume 금지, 실제 Ghostel 연결을 검사한다. SSH stand-in은 원격 명령을 로컬에서 실행하므로 인증과 네트워크는 검증하지 않는다.

실제 Linux/WSL2 빌드, SSH 인증·물리적 네트워크 단절, 원격 sshd 세션 종료 정책, 실제 provider의 대화 재개는 미검증이다. [원격 접속 문서](remote-access.md)의 실제 머신 확인 순서로 이어간다.

### 상주 관리 데몬

`tests/host-daemon-test.py`는 별도 임시 루트에서 최초 동시 기동의 singleton 보장, 잘못된 instance/protocol·과대 frame 거부, 활성 잠금이 있는 데몬의 무단 교체 방지, 관리 데몬 정상 종료·SIGKILL 이후 CLI PID 보존, 응답을 버린 생성 요청의 중복 방지, resume 프로필의 다음 요청 전파 방지를 검증한다. `host-test.py`의 기존 세션 생명주기와 Emacs host ERT 7개도 관리 데몬 경유로 통과했다. Rust 회귀 테스트 45개 통과. 모두 macOS 로컬 가짜 CLI/SSH 검증이며 실제 Linux·WSL2 실행은 아직 수행하지 않았다.

### 단일 파일 설치·제거 — 2026-10-16

macOS arm64에서 `tests/host-install-test.py`가 실제 바이너리를 내장한 `.run` 파일을 임시 디렉터리에 설치해 검증했다. OS/CPU 불일치·payload checksum 불일치 거부, 무관한 기존 실행 파일 보호, 한글·공백·따옴표 경로, 동일 버전 재설치, 실행 중 CLI가 있는 제거 거부, 다른 바이너리로 업데이트 후 기존 PID·이전 release 유지, 종료 후 제거와 기록 보존, 반복 제거·재설치·`--no-start`를 확인했다. macOS의 심볼릭 링크 실행 경로는 canonical path로 고정해 설치본 프로세스의 수명 잠금과 버전별 worker 실행을 보장한다.

같은 소스에서 Rust 단위 12개·통합 33개(총 45개), `host-test.py`와 `host-daemon-test.py`도 통과했다. 실제 Linux/WSL2 설치 및 배포판별 libc 호환성은 아직 검증하지 않았다. 빌드 환경에서 생성한 대상별 `.run` 파일을 두 실제 머신에서 시험해야 한다.

### Ad-hoc 호스트·임의 프로젝트 — 2026-10-16

`tests/host-test.el` 13개 통과. 사전 설정 없는 SSH/TRAMP 대상 등록, 포트 전달, 같은 머신의 다른 프로젝트 경로 통합, 지원하지 않는 hop/메서드·잘못된 대상 거부, 원격 HOME의 안전한 런타임 경로 확장, 현재 TRAMP 버퍼 기본값, 설정된 프로젝트 밖의 생성 요청, 설정 호스트와 임시 호스트의 프로젝트 무관 목록을 확인했다. 기존 가짜 SSH·실제 Ghostel/PTY 연결 및 재접속 테스트도 통과했다. 실제 Linux/WSL2 SSH 인증·TRAMP 연결은 이 검사에 포함하지 않는다.

### SSH를 통한 원격 설치 — 2026-12-20

macOS arm64에서 SSH 대신 로컬 셸을 사용하고 매번 임시 HOME을 만들었다. `host-test.el`의
`eam-host-install-over-ssh-stand-in`을 `EAM_TEST_HOST_BUILD=1` 및
`EAM_TEST_HOST_INSTALLER=/absolute/path/to/package.run`으로 각각 실행했다.
두 경로에서 실제 관리 데몬 시작과 프로토콜 응답을 확인했고 두 번째 조회는 재설치하지 않았다.
기본 테스트는 빌드 도구 없이 모의 설치기를 사용한다. 설치 거부, 불확실한 SSH 실패,
목록 갱신 중 설치 금지, 빈 머신 행의 설치 명령도 검사한다.
임시 Emacs 패키지 설치에서 명령 자동 로딩과 스크립트 포함 여부를 확인했다.
실제 SSH 인증·네트워크, Linux·WSL2 빌드와 실행은 이 검사에 포함되지 않는다.

### macOS·Linux 및 Windows OpenSSH 연결 경로 — 2026-12-21

- macOS ARM64에서 SDK 선택 스크립트를 포함한 소스 설치와 관리 데몬 기동을 확인했다. Rust 50개와 Emacs 123개 테스트가 통과했고 GUI 테스트 2개는 건너뛰었다.
- Linux ARM64에서는 네트워크를 차단한 Debian Bookworm 컨테이너에 빌드 입력과 Cargo 캐시를 제공했다. 소스 설치, `host probe`, 관리 데몬 종료, `host-test.py`와 `host-daemon-test.py`를 실행해 PTY 재접속, 한글, 중복 생성 방지, 관리 데몬 재시작과 프로필 격리를 확인했다.
- macOS에서 `EAM_TEST_WSL=Ubuntu-24.04 EAM_TEST_HOST_BUILD=1`로 `eam-host-install-over-ssh-stand-in`을 실행했다. PowerShell에서 모의 `wsl.exe`를 호출해 소스 업로드와 설치 후 재조회를 확인했다. 실제 Windows OpenSSH, WSL2, ConPTY의 동작이나 네트워크 단절 후 생존 여부는 검증하지 않았다.

## Windows 네이티브 원격 데몬 — 2026-12-21

macOS에서 .NET 10 SDK로 win-x64 및 win-arm64 자체 포함 ZIP을 만들고 압축 검사와 PE 아키텍처 확인을 마쳤다. 호스트 ERT 20개가 통과했다. 이 중 Windows 설치 검사는 PowerShell로 ZIP 수신, SHA-256 확인, 압축 해제와 설치 후 조회를 실행하며 SSH와 Windows 작업 등록 부분은 대역을 사용한다. Rust 테스트 50개, Emacs 테스트 125개(화면 검사 2개 생략), 패키지 설치 테스트 48개도 통과했다.

`python3 eam/tests/windows-host-test.py`로 macOS에서 .NET 데몬과 클라이언트 간 파이프 요청, 잘못된 경로 거부, 종료를 확인했다. Windows에서는 .NET 10 SDK와 .NET Framework C# 컴파일러가 있는 테스트 머신에서 같은 명령으로 ConPTY 생성, 중복 생성 방지, 입력, 재접속, 종료도 검사한다. 이 로컬 검사는 Windows 실기 시험과 별도로 수행했다.

Windows 11 x64 실기에서는 OpenSSH 일반 연결과 PTY 연결, PowerShell 7을 통한 ZIP 수신, 사용자 작업 등록, Emacs에서 데몬 응답을 확인했다. Claude와 Codex 모두 Ghostel 화면을 분리한 뒤 목록에서 접속자 0명과 실행 상태를 확인했고, 같은 PID로 재접속해 CLI 화면을 확인했다. 이후 두 테스트 CLI를 종료했다. 대화 요청, 저장된 대화 재개, 재부팅, ARM64 실기 시험은 수행하지 않았다.
