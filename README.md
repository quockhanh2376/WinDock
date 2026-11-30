# WinDock — Bộ Icon & Tích hợp Tauri 2 (Windows 11 + Ubuntu)

## Cấu trúc gói
- `ui/assets/icons.svg`: SVG Sprite chứa đủ 16 UI icons (dùng chung cho Windows & Ubuntu, không cần Node/bundler).
- `ui/styles/icons.css`: Bộ class CSS màu trạng thái NIC (Internet / Connected / Disabled) và UI accent.
- `ui/preview.html`: Mở trực tiếp bằng trình duyệt để xem trước toàn bộ 16 icon ở các mức zoom 80%–150%.
- `src-tauri/icons/`:
  - `icon.ico`: Windows multi-size icon (16, 24, 32, 48, 64, 128, 256 px).
  - `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `app-icon-1024.png`: Icon ứng dụng cho Windows & Ubuntu (`.deb` / AppImage).
  - `tray-win.png`, `tray-win-dark.png`: Tray icon 32×32 cho Taskbar tối/sáng của Windows 11.
  - `tray-linux.png`, `tray-linux-symbolic.svg`: Tray icon 22×22 đơn sắc trắng cho Top Bar Ubuntu (GNOME AppIndicator).
- `src-tauri/src/tray.rs`: Mã mẫu Rust khởi tạo System Tray đa nền tảng (Windows + Linux) kèm menu chuẩn theo `SPEC.md`.
- `src-tauri/tauri.conf.snippet.json`: Đoạn cấu hình `bundle.icon` cho Tauri 2.
- `design/`: Ảnh concept gốc độ phân giải cao.

## Tích hợp nhanh
1. Copy `ui/assets/icons.svg` và `ui/styles/icons.css` vào thư mục frontend của Tauri.
2. Copy thư mục `src-tauri/icons/` vào `src-tauri/icons/` của dự án.
3. Gộp `src-tauri/tauri.conf.snippet.json` vào `src-tauri/tauri.conf.json`.
4. Trên Ubuntu, đảm bảo cài thư viện AppIndicator khi build Tauri:
   ```bash
   sudo apt install libayatana-appindicator3-dev
   ```
