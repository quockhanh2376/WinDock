# WinDock — Đặc tả (v0.1, chờ duyệt)

Widget thông tin máy, nằm trên **lớp Desktop của Windows 11**: luôn nằm dưới, các cửa sổ khác đè lên được, Win+D vẫn thấy.
Công nghệ: **Rust + Tauri 2**, giao diện HTML/CSS/JS (không dùng Node). Ubuntu: làm sau, kiến trúc tách phần "lấy dữ liệu theo OS" để thêm Linux dễ.

## 1. Nội dung hiển thị

| Nhóm | Chi tiết | Làm mới |
|---|---|---|
| **Máy** | Hostname, user đang đăng nhập, Domain/Workgroup, Windows edition + version + build (vd `11 IoT Enterprise LTSC 24H2 · 26100`) | lúc mở + khi đổi |
| **Uptime** | Boot lúc `dd/MM/yyyy HH:mm:ss` · Đã chạy `N ngày HH:MM:SS` | 1 giây |
| **CPU / RAM** | % CPU, RAM dùng/tổng (thanh bar) | 1 giây |
| **Public IP** | IP WAN (1 dòng, click copy) | kiểm tra 1 phút/lần, **chỉ cập nhật giao diện khi IP đổi**; kiểm tra ngay khi trạng thái NIC thay đổi |
| **NICs** | Số NIC + danh sách | 3 giây |
| ~~Ổ đĩa~~ | Không hiện | — |

### NIC
- **Chỉ NIC vật lý** (LAN, Wi-Fi…). NIC ảo (Hyper-V, WSL, VPN, VMware/VirtualBox, Loopback) **không hiện**.
- Màu trạng thái:
  - 🟢 **Ra Internet** (màu riêng): NIC mang default route có metric thấp nhất **và** Windows (NCSI) báo "Internet access".
  - ⚪ **Đang kết nối** (sáng): Up, có IP, nhưng không phải NIC ra Internet.
  - ⚫ **Không kết nối / Disabled** (mờ).
- Dòng gọn: `Tên NIC · IPv4/subnet · trạng thái`. **Click để mở rộng**: MAC, Gateway, DNS, tốc độ link, DHCP/Static.
- Không hiện IPv6.
- **Bật/Tắt NIC** bằng công tắc trên từng NIC. **Luôn hỏi xác nhận** trước khi tắt (hộp xác nhận ngay trên widget). Bật không cần hỏi.

## 2. Vị trí & hành vi cửa sổ
- Nằm trên lớp Desktop (gắn vào Progman/WorkerW — cùng lớp icon desktop), cửa sổ khác đè lên được, Win+D vẫn hiện, không có nút trên taskbar, không xuất hiện trong Alt-Tab, không cướp focus.
- **Kéo thả đi bất kỳ đâu**, sang **màn hình nào cũng được**; nhớ vị trí sau khởi động lại. Nếu màn hình đó bị rút → tự về màn hình chính.
- **Nút 🔒 Lock trên widget**: khoá thì không kéo được; mở khoá thì kéo lại được.
- Tự gắn lại nếu Explorer bị khởi động lại.

## 3. Giao diện
- Thẻ **tối bán trong suốt**, bo góc, chữ sáng.
- Đổi **cỡ/zoom** (80% → 150%) và **độ trong suốt** trong menu tray.
- Ngôn ngữ **English / Tiếng Việt**, chuyển trong menu tray.

## 4. Thao tác
- **Click để copy**: Hostname, IP, MAC, Public IP, Gateway, DNS (hiện thông báo nhỏ "Copied").
- **Thu gọn/mở rộng** từng NIC.
- Nút **mở Network Connections** (`ncpa.cpl`).
- Bật/tắt NIC (mục 1).

## 5. Menu khay hệ thống (tray)
Lock position · Zoom (80/100/125/150%) · Opacity (60/75/90%) · Language (EN/VI) · Start with Windows · Quit.

## 6. Quyền & khởi động
- WinDock cần quyền **Administrator** để bật/tắt NIC.
- "Start with Windows" = tạo **Scheduled Task** chạy lúc logon với *Run with highest privileges* → không hỏi UAC mỗi lần.
- Cấu hình lưu tại `%APPDATA%\WinDock\config.json` (vị trí, lock, zoom, opacity, ngôn ngữ, NIC đang mở rộng).

## 7. Cách lấy dữ liệu (Windows)
- Máy/OS: `GetComputerNameExW`, registry `HKLM\...\CurrentVersion` (DisplayVersion, CurrentBuild, EditionID).
- Uptime: `GetTickCount64`; Boot time = now − uptime.
- CPU/RAM: crate `sysinfo`.
- NIC: `GetAdaptersAddresses` (IP, subnet, MAC, gateway, DNS, speed, DHCP, loại NIC/physical); route mặc định: `GetIpForwardTable2`; Internet: `INetworkListManager` (NCSI).
- Bật/tắt NIC: WMI `MSFT_NetAdapter.Enable/Disable` (cùng cơ chế với `Enable-NetAdapter`).
- Public IP: HTTPS GET `https://api.ipify.org` (chỉ gửi request, không gửi dữ liệu máy).

## 8. Kiểm thử
1. Mở widget → đủ các mục, uptime nhảy từng giây.
2. Mở cửa sổ khác lên → đè lên widget. Win+D → widget vẫn hiện.
3. Kéo sang màn hình khác, Lock, khởi động lại app → đúng vị trí, không kéo được khi Lock.
4. Rút dây LAN / tắt Wi-Fi → NIC chuyển mờ trong ≤ 3s; màu Internet chuyển sang NIC còn lại.
5. Tắt/bật NIC từ widget → có hỏi xác nhận, trạng thái cập nhật.
6. Đổi EN/VI, zoom, opacity → áp dụng ngay và được nhớ.
7. Restart Explorer → widget tự gắn lại.
8. Bật "Start with Windows", đăng xuất/đăng nhập → tự chạy, bật/tắt NIC không hỏi UAC.
