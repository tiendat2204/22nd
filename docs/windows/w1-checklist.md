# W1 hand-check trên Windows (owner)

Làm theo thứ tự. Tick ☐ → ✅ / ❌ và ghi chú bên cạnh. Hàng đỏ ở nhóm Terminal, Gõ tiếng Việt hoặc Đóng/kill sẽ chặn W2.

## 0. Chuẩn bị

- Windows 10 1809+ hoặc Windows 11, x64.
- rustup (host `x86_64-pc-windows-msvc`) + Visual Studio Build Tools, workload "Desktop development with C++".
- Git for Windows. PowerShell 7 là tùy chọn (xem J bên dưới).
- Unikey và/hoặc EVKey; bật bàn phím Windows Vietnamese (Telex).
- Lấy code: `git fetch && git checkout w1`
- Bản build dùng static CRT, nên máy khác không cần cài VC++ redistributable.
- Nếu sau này thử file zip tải về: chuột phải → Properties → Unblock trước khi giải nén; ghi lại mọi cảnh báo SmartScreen/Defender.

## 1. Chạy spike trước

```
cargo run -p twenty2nd-win-spike --release
```

Làm 9 mục trong `spikes/win-conpty/README.md` ("What to try"): prompt < 2 s, `133;A/B/D` + `7;file://`, `cd 'Tài liệu'`, `$PROFILE`, màu, gõ `Tiếng Việt có dấu` (Unikey / EVKey / Windows Telex), resize, Ctrl+C/Ctrl+V, `winver`. Ghi kết quả vào `docs/windows/spike-notes.md` (pass/fail từng mục, build Windows, tên IME, ảnh chụp debug strip nếu lỗi).

## 2. Chạy app

```
cargo run -p twenty2nd
```

Dùng lệnh này (không dùng zip) để thấy lỗi trong console. Log nằm ở `%APPDATA%\22nd\22nd.log`; mọi dữ liệu ở `%APPDATA%\22nd\` (`TWENTY2ND_HOME=C:\tmp\22nd-test` để đổi chỗ). Nếu bản release không hiện cửa sổ, đọc log rồi báo lại.

## 3. Các mục kiểm tra

### Terminal

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| T1 | Mở app | Banner vàng "running without the daemon"; cửa sổ PowerShell có prompt | ☐ |
| T2 | Nhìn header pane, rồi `cd` vài nơi | Header dạng `PS C:\…>` và đổi theo `cd` | ☐ |
| T3 | `cd` vào `C:\Users\…\Tài liệu`, sang ổ `D:\`, vào UNC share (nếu có) | Header theo từng lần (UNC giữ `\\srv\share\path`) | ☐ |
| T4 | Chạy `claude`, `codex` | Full-screen đúng: màu, spinner, cuộn, Esc; Shift+Tab đổi mode; Shift+Enter xuống dòng (Ctrl+Enter gửi Enter như trên macOS) | ☐ |
| T5 | `ping -t localhost` rồi Ctrl+C | Dừng ping | ☐ |
| T6 | Bôi chọn text, Ctrl+C; rồi Ctrl+C không chọn | Có chọn: copy, không gửi `^C`. Không chọn: ngắt lệnh | ☐ |
| T7 | Bôi chọn, Ctrl+Shift+C (2 lần khi Claude đang chạy) | Copy; Claude **không** bị ngắt/thoát | ☐ |
| T8 | Ctrl+V và Shift+Insert | Dán đúng, kể cả tiếng Việt | ☐ |
| T9 | Dán nhiều dòng vào PowerShell và vào Claude | PowerShell nhận đủ dòng; Claude dán bracketed, không tự chạy từng dòng | ☐ |
| T10 | PSReadLine: Alt+B / Alt+F, Alt+. | Nhảy theo từ; Alt+. chèn đối số cuối; không gõ ra `b` / `f` | ☐ |
| T11 | Trong Claude: Alt+V, Alt+P, Alt+T | Dán ảnh clipboard; các phím hoạt động như `/help` ghi | ☐ |
| T12 | Alt+Shift+= và Alt+Shift+- | Split ngang/dọc, **không** gõ ra `+` hoặc `_` ở prompt | ☐ |
| T13 | Ctrl+Shift+F, F3, Shift+F3 | Tìm trong scrollback | ☐ |
| T14 | Nếu bố cục có AltGr: gõ ký tự AltGr | Gõ bình thường | ☐ |
| T15 | `exit` trong shell | Pane hiện trạng thoát như bản macOS | ☐ |

### Gõ tiếng Việt

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| V1 | Unikey Telex: gõ `Tiếng Việt có dấu` ở prompt và trong `claude` | Không lặp chữ, không mất dấu; Backspace xóa đúng 1 ký tự | ☐ |
| V2 | Như V1 với EVKey Telex | Như V1 | ☐ |
| V3 | Như V1 với Windows Vietnamese Telex (IME) | Như V1 | ☐ |
| V4 | Dán `Tiếng Việt có dấu` từ app khác | Nguyên vẹn | ☐ |
| V5 | `mkdir 'Tài liệu'; cd 'Tài liệu'; Get-Location` | Hiện đúng đường dẫn, header đúng | ☐ |
| V6 | Ctrl+Shift+bất kỳ | Không bật/tắt Unikey/EVKey hoặc đổi ngôn ngữ nhập Windows | ☐ |

### Phím tắt

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| K1 | Ctrl+Shift+T / Ctrl+Shift+K | Mở launcher | ☐ |
| K2 | Ctrl+Alt+T | Mở tab Claude | ☐ |
| K3 | Ctrl+F4 | Đóng tab | ☐ |
| K4 | Ctrl+Shift+G | Mở CHANGES | ☐ |
| K5 | Ctrl+, | Mở Accounts (chỉ là màn hình trống/giới hạn, xem W3) | ☐ |
| K6 | Các phím tắt nhóm (group shortcuts) theo bảng đã duyệt | Đúng lệnh, **không** gõ gì vào shell | ☐ |

### Launcher, git, worktree

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| L1 | Mở Claude / Codex từ launcher | Tab gõ `& 'C:\…\claude.cmd'` (hoặc `.exe`), không phải `claude` trần; chạy được. Với `.cmd`, ghi lại Ctrl+C có hỏi "Terminate batch job (Y/N)?" không | ☐ |
| G1 | Thêm repo bằng đường dẫn gõ chữ thường / dùng `/`; repo có dấu cách và tiếng Việt; một repo trên ổ khác | Thêm được; sidebar hiện branch và Δ | ☐ |
| G2 | Thêm một thư mục không phải git (Folder), mở shell | Shell bắt đầu ở thư mục đó (không phải `C:\Windows`); `Get-Location` không có `\\?\` | ☐ |
| G3 | Tạo worktree từ branch mới, với tên có dấu cách, tên tiếng Việt, và trên ổ khác | Sidebar hiện, không báo lỗi | ☐ |
| G4 | Xóa worktree đó | Preview hiện đúng thay đổi sẽ mất; không bao giờ báo "checked out elsewhere" | ☐ |
| G5 | Ctrl+Shift+G (CHANGES) | Liệt kê file và diff bằng `git.exe`; không nháy cửa sổ console khi refresh | ☐ |
| G6 | Đổi tên `git.exe` khỏi PATH | App báo "git.exe not found on PATH", không crash | ☐ |
| G7 | Đóng app khi CHANGES đang diff repo lớn | Task Manager không còn `git.exe` | ☐ |

### Đóng / kill / RAM

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| C1 | Đóng pane hoặc cửa sổ khi terminal còn chạy | App hỏi xác nhận trước | ☐ |
| C2 | Đóng pane đang chạy `ping -t 127.0.0.1` | Đóng trong ~2 s; Task Manager không còn `ping.exe` / `pwsh.exe` / `conhost.exe` / `OpenConsole.exe` của nó | ☐ |
| C3 | Đóng pane đang chạy `claude` giữa lúc trả lời; mở lại `claude` ở thư mục đó | Đóng trong ~3 s; không báo "session locked" hay lịch sử hỏng | ☐ |
| C4 | `Start-Process notepad` trong pane rồi đóng pane; `code .` khi VS Code chưa chạy rồi đóng pane | Notepad / VS Code đóng theo (job). Notepad mở từ Start menu không bị đụng. Owner quyết định chấp nhận việc VS Code đóng không | ☐ |
| C5 | Quit app khi còn terminal; sau đó xem Task Manager | Không còn `conhost.exe`, `OpenConsole.exe`, shell hay con nào của 22nd | ☐ |
| R1 | RAM (tab Details, Private working set) khi 0 / 3 / 10 pane: `22nd.exe` + các `conhost.exe` con | Ghi 3 số, so với mục tiêu 150 MB | ☐ |

### Môi trường

| ID | Làm gì | Kỳ vọng | ☐ |
|---|---|---|---|
| E1 | oh-my-posh / starship trong `$PROFILE` | Prompt vẫn vẽ đúng, header và dấu `133` vẫn hoạt động | ☐ |
| E2 | `cd` vào UNC path (`\\srv\share\…`) | Header và tab mới giữ đúng `\\srv\share\path` (dùng OSC 9;9) | ☐ |
| E3 | Hiển thị 125% / 150%; kéo cửa sổ giữa 2 màn khác DPI | Chữ nét; lưới khớp `$Host.UI.RawUI.WindowSize` | ☐ |
| E4 | J: máy chỉ có Windows PowerShell 5.1 (hoặc tạm đổi tên `pwsh`) | Marks, header và prompt của profile đều chạy. pwsh bản Store bị bỏ qua và dùng 5.1 (đúng thiết kế) | ☐ |
| E5 | `winver` | Ghi số build Windows, GPU (hoặc RDP/VM) | ☐ |
| E6 | Defender/SmartScreen | Ghi lại mọi cảnh báo hoặc pane trống (nghi do `-EncodedCommand`) | ☐ |
| E7 | Sau `cargo test --workspace`, mở `ConsoleHost_history.txt` | Không có dòng `exit 7` / `Tiếng Việt` do test ghi vào | ☐ |

## Giới hạn đã biết của W1 (không phải lỗi)

- Terminal đóng cùng app; chưa có daemon (đến W2).
- Accounts và quota đến W3.
- Notifications và keep-awake đến W4.
- Ctrl+Insert khi không có vùng chọn gửi `^C`.
- Chạy `claude` qua `claude.cmd` có thể hỏi "Terminate batch job"; nên dùng bản `claude.exe` native.

## 4. Báo lại thế nào

Với mỗi hàng lỗi gửi: ảnh chụp màn hình + ID hàng, file `%APPDATA%\22nd\22nd.log`, và output của `cargo test --workspace`. Kèm số build (`winver`) và tên IME đang dùng.
