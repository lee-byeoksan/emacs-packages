# 설치·업데이트·복구

EAM은 Rust native runtime을 처음 사용할 때 빌드한다. 실행에 Python은 필요 없다. macOS 검증 환경은 Emacs for Mac OS X 30.1, Ghostel 0.53.0이다. Git은 worktree에 필요하다.

1. Ghostel과 공식 Claude/Codex CLI를 준비하고 CLI에서 구독 계정으로 로그인한다.
2. 최초 빌드를 위해 아래 절차로 Rust/Cargo와 OS별 C 빌드 도구를 준비한다. EAM은 이 도구를 자동 설치하지 않는다.
3. [use-package 예제](package-testing.md)를 적용하고 `M-x eam-native-build`로 빌드하거나 `eam-new` 첫 실행의 자동 빌드를 사용한다. 설정 로딩만으로 빌드·AI·새 GUI는 실행하지 않는다.
4. `C-c a n`으로 provider와 프로젝트를 선택한다. 기본 입력은 터미널이며 외부 편집 버퍼는 `C-c C-c` 반환, `C-c C-k` 취소다.

## 패키지 사용자용 최초 빌드 준비

`use-package :vc`나 `package-install-file`로 설치해도 이 과정이 필요하다. 패키지는 Rust 실행 파일의 소스를 포함하며, EAM이 설치된 소스를 직접 빌드하므로 별도 개발용 clone이나 저장소의 테스트 스크립트 실행은 필요 없다. Rust는 runtime을, C 컴파일러는 함께 포함된 SQLite를 빌드하는 데 사용한다. 최초 설치와 소스가 바뀐 업데이트의 빌드에는 의존성을 다운로드할 네트워크 연결이 필요하다. 캐시된 실행 파일을 실행할 때는 Cargo가 필요 없지만, 다음 업데이트의 재빌드를 위해 도구를 유지하는 편이 좋다.

### macOS

Emacs가 아닌 **터미널 앱**에서 실행한다.

1. C 컴파일러와 macOS SDK를 설치한다. 뜨는 설치 창에서 설치를 완료한 뒤 다음 단계로 진행한다. 이미 설치되어 있다는 메시지가 나오면 확인 명령으로 넘어간다. 전체 Xcode 앱은 필요 없다.

   ```sh
   xcode-select --install
   ```

2. Rust 공식 설치 도구인 rustup을 실행하고 기본 설치를 선택한다. Rust 컴파일러와 Cargo가 함께 설치된다.

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   . "$HOME/.cargo/env"
   ```

3. 설치 결과를 확인한다.

   ```sh
   xcrun --find clang
   xcrun --show-sdk-path
   rustc --version
   cargo --version
   ```

공식 안내: [Apple Command Line Tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools/), [Rust 설치](https://rust-lang.org/tools/install/).

### Ubuntu / Debian / Ubuntu 기반 WSL2

Linux 터미널에서 실행한다. WSL2에서는 Windows 쪽이 아닌 WSL 배포판 안에 설치하며, Emacs도 해당 Linux 환경에서 실행한다. 이 절은 로컬 Emacs용이다. Windows를 원격 머신으로 쓰려면 [Windows 네이티브 설치](remote-access.md#windows-네이티브-설치)를 따른다.

```sh
sudo apt update
sudo apt install build-essential curl ca-certificates
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
cc --version
rustc --version
cargo --version
```

다른 Linux 배포판에서는 해당 패키지 관리자로 C 컴파일러·링커·libc 개발 헤더를 설치한 뒤 같은 rustup 절차를 따른다. [Rust 설치 안내](https://doc.rust-lang.org/book/ch01-01-installation.html), [Ubuntu build-essential](https://packages.ubuntu.com/jammy/build-essential)을 참고한다.

### Emacs에서 빌드

EAM 설정을 로드한 Emacs에서 `M-x eam-native-build RET`를 실행한다. `*EAM native build*` 버퍼에서 진행 상황을 확인하고, 완료 안내가 나오면 `M-x eam-new RET` 등 원래 명령을 다시 실행한다. 빌드 중 취소는 `C-c C-k`다. 설정을 로드하는 것만으로는 빌드하지 않는다.

빌드가 실패하거나 취소되면 같은 Emacs 세션에서는 자동 재시도하지 않는다. 도구 누락 오류도 마찬가지다. 원인을 해결한 뒤 `M-x eam-native-build`를 명시적으로 실행해 재시도한다. 진행 중인 빌드를 백그라운드 기능이 다시 확인해도 로그 버퍼를 반복해서 열지 않는다. Emacs를 새로 시작하면 최초 자동 빌드는 다시 허용된다.

macOS에서는 Cargo 실행 전에 작은 Rust 프로그램을 링크해 SDK 호환성을 검사한다. `SDKROOT` 또는 기본 SDK에서 `tapi error`·`unknown architecture`·`malformed file` 오류가 나면 같은 SDK 디렉터리에 설치된 다른 macOS SDK를 검사한다. 성공한 SDK를 빌드 프로세스의 환경과 링커 인수에 적용하고 경로를 로그에 남긴다. 시스템 SDK 선택과 Emacs 전역 환경은 변경하지 않는다. 호환되는 SDK가 없거나 다른 종류의 도구 오류가 나면 중단한다. 이 사전 검사는 백그라운드 빌드의 일부이며 동일하게 취소할 수 있다.

`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, macOS 대상의 `CARGO_TARGET_*_LINKER` 환경변수를 명시한 경우 자동 SDK 선택을 건너뛰고 사용자 설정을 따른다. Cargo 설정 파일로 별도 toolchain을 구성했다면 `(setq eam-native-macos-auto-sdk nil)`로 자동 선택을 끌 수 있다.

### 설치했는데 빌드가 안 될 때

- **Rust/Cargo를 설치하라는 오류:** EAM은 PATH에 없으면 `~/.cargo/bin/cargo`도 찾는다. 비표준 위치에 설치했다면 터미널의 `command -v cargo` 결과를 다음처럼 지정한다.

  ```elisp
  (setq eam-native-cargo-executable "/실제/설치/경로/cargo")
  ```

  GUI Emacs는 터미널과 PATH가 다를 수 있다. 환경 설정을 바꾼 뒤에는 Emacs를 완전히 종료하고 다시 실행한다.
- **Rust 버전이 낮거나 기본 toolchain이 없다는 오류:** 현재 `Cargo.toml`의 최소 Rust 버전은 1.85이며, 잠긴 의존성이 더 높은 버전을 요구할 수 있으므로 최신 stable을 사용한다. rustup으로 설치했다면 터미널에서 `rustup update stable`, `rustup default stable`을 실행한 뒤 재시도한다.
- **`cc`/링커/SDK 관련 오류:** 위 OS별 C 도구 설치 및 확인 명령을 실행한다. macOS 업데이트 후라면 Command Line Tools의 소프트웨어 업데이트도 확인한다.
- **의존성 다운로드 오류:** `*EAM native build*`의 네트워크·프록시·인증서 오류를 해결하고 `M-x eam-native-build`를 다시 실행한다.

빌드 도구 없이 사용하려면 현재 패키지와 호환되고 대상 OS·CPU에 맞는 사전 빌드 `eam-runtime`이 있어야 한다. 실행 권한이 있는 파일의 절대 경로를 `eam-native-executable`에 지정할 수 있다. `eam-native-auto-build`만 끄는 것으로 실행 파일이 설치되지는 않는다.

## 업데이트와 세션 복구

일반 지속 세션에서 Emacs만 종료했다면 `eam-attach`로 살아 있는 세션을 연결한다. quick은 연결 종료 시 CLI도 종료되므로 유지하려면 닫기 전에 `eam-persist`를 실행한다. CLI 자체가 종료됐으면 `eam-resume`에서 저장 대화를 선택해 새 CLI로 재개한다. Python 구현에서 실행한 기존 세션은 자동 변환하지 않으며 native 사용을 위해 정상 종료 후 재개한다.

업데이트는 패키지 코드를 갱신한 뒤 새 Emacs에서 로드한다. native 소스가 달라졌으면 새 캐시에 빌드하며 실행 중인 바이너리는 덮어쓰지 않는다. `eam-directory`를 `~/.eam/`으로 지정하면 Emacs 프로필을 교체해도 세션 기록·빌드 캐시를 따로 유지할 수 있다. provider 원본 대화 위치는 바꾸지 않는다.

[세부 runtime·한계](native-runtime.md), [패키지 검증](package-testing.md), [사용 매뉴얼](user-guide.md). 이전 doctor/setup/GUI Python 스크립트는 당시 개발 실험이며 현재 설치 절차의 필수 단계가 아니다.
