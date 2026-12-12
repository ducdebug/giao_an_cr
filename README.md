# Ghép Giáo Án (Rust + Tauri v2)

Ứng dụng desktop Windows hỗ trợ giáo viên nhặt, sắp xếp, chuẩn hóa định dạng, sửa lỗi cục bộ (offline hoặc qua AI có kiểm duyệt chặt chẽ bởi Rust) và xuất file giáo án `.docx` mở sạch trên Microsoft Word.

## Kiến trúc Cargo Workspace

```text
giao_an_cr/
├── Cargo.toml                 # Cargo workspace (unsafe_code = forbid, clippy)
├── crates/
│   ├── ir/                    # Mô hình IR 1.0, bất biến INV-01..08, cụm hàng nguyên tử
│   ├── docx_reader/           # Đọc & kiểm tra an toàn OOXML (ZIP bomb, .doc, mật khẩu, EX-13)
│   ├── docx_writer/           # Ghi OOXML chuẩn ECMA-376, ghi nguyên tử + kiểm tra đọc lại
│   ├── normalizer/            # Hồ sơ chuẩn A4, TCVN3/VNI -> Unicode, sửa nhanh offline
│   ├── composer/              # Ghép mảnh, kèm hàng tiêu đề, nối bảng liền kề
│   ├── session/               # Tự động lưu phiên nguyên tử, snapshot file nguồn, Undo/Redo
│   ├── ai_gateway/            # Trait AiProvider (Gemini & OpenAI-compatible), keyring, V-01..14
│   └── cli/                   # CLI nội bộ: inspect, roundtrip, gen-corpus
├── src-tauri/                 # Lớp vỏ mỏng Tauri v2 (32 IPC commands, catch_unwind, capabilities)
├── ui/                        # Giao diện Vite + TypeScript + CSS thuần (4 bước wizard, UI-01..09)
└── tests/corpus/              # Bộ fixture kiểm thử tự động (.docx hợp lệ & file lỗi)
```

## Chạy & Kiểm thử cục bộ

### 1. Chạy toàn bộ kiểm thử & lint phần lõi Rust
```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

### 2. Kiểm thử khứ hồi bằng CLI
```powershell
cargo run -p cli -- gen-corpus tests/corpus
cargo run -p cli -- inspect tests/corpus/TC_D03_table_3col_vmerge.docx
cargo run -p cli -- roundtrip tests/corpus/TC_D03_table_3col_vmerge.docx out.docx
```

### 3. Build giao diện & chạy ứng dụng Desktop

**Cách 1 — Chạy ngay không cần dev server (nhúng sẵn `ui/dist`):**
```powershell
cd ui
npm install
npm run build
cd ..
cargo run -p ghep-giao-an-app --features custom-protocol
```

**Cách 2 — Chế độ dev có hot-reload giao diện (`localhost:1420`):**
- Nếu đã cài Tauri CLI (`cargo install tauri-cli --version "^2"`):
  ```powershell
  cd src-tauri
  cargo tauri dev
  ```
- Nếu chạy không qua `tauri-cli`, mở 2 terminal:
  - Terminal 1: `cd ui; npm run dev`
  - Terminal 2: `cargo run -p ghep-giao-an-app`
