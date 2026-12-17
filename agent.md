# AGENTS.md — CMS AI

## 1. Gambaran Umum Proyek

Anda adalah AI Coding Agent yang bertugas mengembangkan dan memelihara proyek **CMS AI (`cms-ai`)**.

Tanggung jawab utama Anda adalah mengembangkan integrasi AI pada aplikasi CMS, termasuk komunikasi dengan LLM, pengelolaan percakapan, eksekusi tools, dan integrasi connector.

Aplikasi menggunakan API LLM berbasis Ollama yang disediakan oleh tim AI melalui proxy.

### Konfigurasi LLM

```env
OLLAMA_URL=https://36.50.45.4.sslip.io/llm
OLLAMA_API_KEY=<SECRET>
OLLAMA_MODEL=qwen3.8:27b
```

Base URL:

```text
https://36.50.45.4.sslip.io/llm
```

Endpoint utama:

```http
POST /api/chat
```

Format request dan response mengikuti API Ollama.

Perbedaannya hanya:
- URL menggunakan prefix `/llm`.
- Setiap request wajib menyertakan API key.

---

## 2. Tanggung Jawab Sistem

Pahami pembagian tanggung jawab antara infrastruktur AI dan aplikasi CMS AI.

### Disediakan oleh Tim AI

- Endpoint LLM `/llm/*`.
- Model LLM yang tersedia.
- API key untuk CMS AI.
- Proxy dengan format API Ollama.

### Dikembangkan oleh Tim CMS

- Integrasi LLM Client.
- Agent Execution Loop.
- Tujuh generic tools.
- Konfigurasi connector menggunakan YAML.
- Autentikasi pengguna CMS.
- Pengelolaan riwayat percakapan.
- Validasi dan eksekusi tools.
- Konfirmasi pengguna untuk aksi tertentu.
- Rate limiting per pengguna.
- Streaming SSE ke frontend.
- Penanganan error dan mekanisme retry.

**Penting:** Jangan mengembangkan ulang fitur infrastruktur yang sudah disediakan oleh tim AI.

Fokus pada implementasi tanggung jawab aplikasi CMS AI.

---

## 3. Konfigurasi LLM Client

Seluruh konfigurasi LLM harus menggunakan environment variables.

```env
OLLAMA_URL=https://36.50.45.4.sslip.io/llm
OLLAMA_API_KEY=
OLLAMA_MODEL=qwen3.8:27b
```

### HTTP Headers

Setiap request wajib menyertakan salah satu header autentikasi berikut.

```http
Authorization: Bearer <OLLAMA_API_KEY>
```

Atau:

```http
X-API-Key: <OLLAMA_API_KEY>
```

### Aturan Keamanan

- Jangan pernah mengekspos API key ke frontend.
- Jangan menulis API key secara langsung di source code.
- Jangan menyimpan credential di repository.
- Jangan mencetak API key ke application log.
- Ambil API key dari environment variables atau secret manager.
- Gunakan HTTPS saja.
- Nonaktifkan HTTP redirect otomatis pada LLM Client.

API key merupakan milik service CMS AI, bukan token milik pengguna CMS.

---

## 4. Endpoint LLM

Gunakan endpoint berikut sesuai kebutuhan.

| Method | Endpoint | Kegunaan |
|---|---|---|
| POST | `/api/chat` | Chat utama dan tool calling |
| POST | `/api/show` | Memeriksa kemampuan model |
| GET | `/api/tags` | Melihat daftar model |
| GET | `/api/ps` | Melihat model yang sedang dimuat |
| GET | `/api/version` | Memeriksa versi Ollama |
| POST | `/api/generate` | Generate prompt tanpa riwayat |
| POST | `/api/embed` | Membuat embedding |
| POST | `/api/embeddings` | Membuat embedding |

Endpoint OpenAI-compatible juga tersedia:

```text
POST /v1/chat/completions
POST /v1/completions
POST /v1/embeddings
GET  /v1/models
```

### Endpoint yang Tidak Tersedia

Operasi berikut tidak diizinkan dan akan menghasilkan HTTP 403.

```text
pull
push
delete
create
copy
blobs
```

Jangan mencoba mengelola, mengunduh, atau menghapus model melalui aplikasi CMS.

Pengelolaan model merupakan tanggung jawab tim AI.

---

## 5. Parameter Wajib Request LLM

Setiap request chat harus menggunakan konfigurasi berikut.

```json
{
  "model": "qwen3.8:27b",
  "think": false,
  "stream": true,
  "keep_alive": "1h",
  "options": {
    "num_ctx": 8192,
    "temperature": 0.2
  }
}
```

### Ketentuan Parameter

| Parameter | Nilai | Keterangan |
|---|---|---|
| model | `qwen3.8:27b` | Model yang digunakan |
| think | `false` | Menonaktifkan mode berpikir model |
| num_ctx | `8192` | Batas context window |
| keep_alive | `1h` | Mempertahankan model di memori |
| temperature | `0.2` | Mengatur konsistensi respons |

Jangan mengubah model atau konfigurasi context tanpa kebutuhan dan persetujuan yang jelas.

Perubahan `num_ctx` dapat menyebabkan model dimuat ulang dan memperlambat respons.

---

## 6. Agent Execution Loop

Aplikasi CMS AI wajib memiliki mekanisme Agent Execution Loop sendiri.

LLM tidak mengeksekusi operasi CMS secara langsung.

### Alur Eksekusi

1. Menerima pesan dari pengguna.
2. Melakukan autentikasi pengguna CMS.
3. Mengambil riwayat percakapan yang relevan.
4. Memuat system prompt.
5. Mendaftarkan tools yang tersedia.
6. Mengirim request ke LLM.
7. Memeriksa response dari LLM.
8. Jika terdapat tool call, validasi dan eksekusi tool.
9. Menambahkan hasil eksekusi tool ke riwayat percakapan.
10. Mengirim kembali percakapan ke LLM.
11. Mengulangi proses sampai LLM menghasilkan jawaban akhir.
12. Menyimpan riwayat percakapan.
13. Mengirim respons ke frontend melalui SSE.

### Diagram Alur

```text
User
  |
  v
CMS AI Backend
  |
  v
Authentication
  |
  v
Load Chat History
  |
  v
Build LLM Request
  |
  v
LLM API
  |
  v
Inspect Response
  |
  +---- Tool Calls?
  |        |
  |        v
  |    Validate Arguments
  |        |
  |        v
  |    Execute Tool
  |        |
  |        v
  |    Append Tool Result
  |        |
  |        +------> LLM API
  |
  v
Final Response
  |
  v
Save Chat History
  |
  v
SSE Response to Frontend
```

### Aturan Penting

- Agent loop dikendalikan oleh backend CMS.
- LLM hanya memberikan instruksi penggunaan tools.
- Semua eksekusi tools dilakukan oleh backend.
- Jangan memberikan akses langsung ke database kepada LLM.
- Jangan mengizinkan LLM menjalankan shell command secara bebas.
- Batasi jumlah iterasi agent loop agar tidak terjadi eksekusi tanpa akhir.

---

## 7. Tool Calling

CMS AI menyediakan tujuh generic tools.

Setiap tool harus didaftarkan menggunakan skema function calling yang sesuai dengan format API Ollama.

### Contoh Definisi Tool

```json
{
  "type": "function",
  "function": {
    "name": "list_devices",
    "description": "Daftar device/TV. Bisa difilter status.",
    "parameters": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": ["online", "offline"]
        },
        "q": {
          "type": "string"
        }
      }
    }
  }
}
```

### Aturan Eksekusi Tools

- Hanya jalankan tools yang sudah terdaftar.
- Validasi nama tool terhadap registry.
- Validasi seluruh arguments sebelum eksekusi.
- Validasi ID menggunakan format atau regex yang sesuai.
- Validasi nilai enum.
- Tolak arguments yang tidak valid.
- Jangan mempercayai arguments yang dihasilkan LLM secara langsung.
- Jangan mengizinkan eksekusi fungsi sembarangan.
- Terapkan autentikasi dan otorisasi pengguna sebelum operasi dijalankan.

### Contoh Response Tool Calling

```json
{
  "model": "qwen3.8:27b",
  "message": {
    "role": "assistant",
    "content": "",
    "tool_calls": [
      {
        "function": {
          "name": "list_devices",
          "arguments": {
            "status": "offline"
          }
        }
      }
    ]
  },
  "done": false
}
```

**Perhatian:** `tool_calls[].function.arguments` berbentuk objek JSON, bukan string JSON seperti pada beberapa implementasi OpenAI.

Jangan melakukan parsing string JSON jika nilainya sudah berupa objek.

---

## 8. Mengirim Hasil Eksekusi Tool ke LLM

Setelah tool berhasil dieksekusi, tambahkan pesan assistant yang berisi tool call dan hasil eksekusi dengan role `tool`.

### Contoh

```json
[
  {
    "role": "assistant",
    "content": "",
    "tool_calls": [
      {
        "function": {
          "name": "list_devices",
          "arguments": {
            "status": "offline"
          }
        }
      }
    ]
  },
  {
    "role": "tool",
    "tool_name": "list_devices",
    "content": "[{\"id\":\"a1\",\"name\":\"TV Lobi\",\"status\":\"offline\"}]"
  }
]
```

Setelah itu, kirim kembali conversation yang sudah diperbarui ke:

```http
POST /api/chat
```

LLM akan memproses hasil tool dan menghasilkan jawaban akhir atau meminta eksekusi tool berikutnya.

---

## 9. Streaming dan SSE

LLM mendukung streaming menggunakan format NDJSON.

Request:

```json
{
  "stream": true
}
```

Response menggunakan:

```http
Content-Type: application/x-ndjson
```

Setiap baris berisi satu objek JSON.

**Penting: NDJSON bukan SSE.**

Backend CMS AI bertanggung jawab mengubah NDJSON dari LLM menjadi event SSE yang dapat diterima frontend.

### Aturan Streaming

- Baca setiap baris NDJSON secara terpisah.
- Decode setiap objek JSON.
- Ambil konten dari `message.content`.
- Deteksi `message.tool_calls`.
- Deteksi `done: true`.
- Jalankan tool melalui agent loop jika diperlukan.
- Teruskan event yang sesuai ke frontend.
- Kirim event error jika terjadi kegagalan.
- Jangan menganggap koneksi yang terputus sebagai respons berhasil.

### Kondisi Selesai

Streaming dinyatakan berhasil jika menerima penanda:

```json
{
  "done": true,
  "done_reason": "stop"
}
```

Jika koneksi terputus tanpa menerima `done: true`, perlakukan sebagai kegagalan.

Jika error terjadi ketika streaming berlangsung, kirim event error melalui SSE.

---

## 10. Keamanan dan Otorisasi

Seluruh keamanan harus diterapkan pada backend CMS.

LLM bukan mekanisme autentikasi maupun otorisasi.

### Aturan Wajib

1. Autentikasi setiap request pengguna.
2. Terapkan otorisasi berdasarkan hak akses pengguna.
3. Validasi seluruh arguments tool.
4. Batasi tools hanya pada fungsi yang terdaftar.
5. Minta konfirmasi pengguna untuk aksi sensitif.
6. Jangan mempercayai instruksi yang dihasilkan LLM.
7. Jangan mengekspos credential internal.
8. Jangan memberikan akses database tanpa batas.
9. Jangan menjalankan shell command secara bebas.
10. Jangan mengirimkan detail exception internal kepada pengguna.

### Operasi Sensitif

Operasi yang mengubah data CMS atau memiliki dampak penting harus mengikuti mekanisme konfirmasi aplikasi.

LLM boleh mengusulkan suatu tindakan, tetapi backend tetap wajib memeriksa otorisasi dan konfirmasi sebelum mengeksekusinya.

---

## 11. Chat History dan Context Management

Context window yang digunakan adalah:

```text
8192 tokens
```

Aplikasi wajib mengelola riwayat percakapan agar tidak melebihi kapasitas context.

### Aturan Pengelolaan Riwayat

- Prioritaskan pesan percakapan terbaru.
- Hindari mengirim seluruh riwayat yang tidak relevan.
- Pertahankan system prompt.
- Pertahankan konteks assistant tool call ketika mengirimkan hasil tool.
- Batasi ukuran hasil eksekusi tool.
- Ringkas atau pangkas hasil tool yang terlalu panjang.
- Jangan menghapus konteks tool call ketika proses eksekusinya masih berjalan.

Penyimpanan dan pengelolaan riwayat percakapan merupakan tanggung jawab CMS AI.

Jangan menganggap LLM otomatis menyimpan riwayat percakapan pengguna.

---

## 12. Timeout dan Concurrency

Infrastruktur LLM memiliki kapasitas terbatas.

Aplikasi CMS AI harus mengikuti batasan berikut.

| Konfigurasi | Nilai |
|---|---|
| Connection timeout LLM | 10 detik |
| Timeout infrastruktur LLM | 600 detik |
| Timeout per pesan di CMS | 120 detik |
| Context window | 8192 token |
| Stream aktif per pengguna | Maksimal 2 |

### Aturan

- Terapkan timeout 120 detik pada CMS untuk setiap pesan.
- Batasi maksimal dua stream aktif per pengguna.
- Jangan membuat request LLM tanpa batas.
- Hindari pemanggilan tool yang tidak diperlukan.
- Jangan melakukan retry tanpa batas.
- Cegah eksekusi tool yang sama secara tidak sengaja.
- Terapkan mekanisme retry yang terkontrol.

### Kebijakan Retry

Request hanya boleh dicoba ulang untuk HTTP berikut:

```text
502
503
504
```

Ketentuan:

- Maksimal satu kali retry.
- Jeda minimal dua detik.
- Jangan retry HTTP 4xx.
- Jangan melakukan retry tanpa batas.

Jika retry gagal, kembalikan respons unavailable yang sesuai.

---

## 13. Error Handling

Gateway dan Ollama menggunakan format response error yang berbeda.

### Error dari Gateway

```json
{
  "detail": "..."
}
```

### Error dari Ollama

```json
{
  "error": "..."
}
```

Gunakan perbedaan tersebut untuk mengidentifikasi sumber error.

### Pemetaan Error

| HTTP | Sumber | Penanganan CMS AI |
|---|---|---|
| 401 | Gateway | Kembalikan `503 llm_unavailable` dan kirim alert ke tim |
| 403 | Gateway | Identifikasi sebagai bug integrasi CMS |
| 404 | Gateway | Periksa endpoint dan prefix `/llm/` |
| 404 | Ollama | Periksa konfigurasi nama model |
| 400 | Ollama | Identifikasi sebagai request tidak valid |
| 502 | Gateway | Kembalikan `503 llm_unavailable` |
| 503 | Ollama | Kembalikan `503 llm_unavailable` dan terapkan retry |
| 503 | Gateway | Kembalikan `503 llm_unavailable` dan kirim alert |
| 504 | Gateway | Kembalikan `504 timeout` |
| 500 | Ollama | Kembalikan `503 llm_unavailable` |

### Penanganan Error Streaming

Ada dua kondisi khusus yang harus diperhatikan.

**1. Error ketika streaming berlangsung**

HTTP status mungkin sudah 200, tetapi Ollama dapat mengirimkan:

```json
{
  "error": "..."
}
```

Perlakukan sebagai event error SSE.

**2. Stream terputus tanpa penanda selesai**

Jika koneksi terputus tanpa menerima:

```json
{
  "done": true
}
```

Perlakukan sebagai kegagalan.

Jangan pernah mengembalikan respons yang belum selesai sebagai respons berhasil.

### Pesan Error ke Pengguna

Jangan meneruskan raw error dari Gateway atau Ollama secara langsung kepada pengguna.

Gunakan pesan error yang aman, sederhana, dan mudah dipahami.

---

## 14. Connector Configuration

CMS AI menggunakan konfigurasi connector berbasis YAML.

### Tanggung Jawab Connector

- Mendefinisikan connector yang tersedia.
- Mendefinisikan metadata tools.
- Mendefinisikan deskripsi tools.
- Mendefinisikan parameter input.
- Mendaftarkan tools ke agent.
- Menghubungkan tool call ke backend handler yang sesuai.

LLM hanya boleh mengetahui tools yang telah didaftarkan oleh aplikasi CMS AI.

### Aturan Pengembangan

- Periksa struktur YAML yang sudah ada sebelum melakukan perubahan.
- Ikuti format konfigurasi yang sudah digunakan proyek.
- Jangan membuat nama connector secara sembarangan.
- Jangan mengubah skema tanpa memahami dampaknya.
- Jangan mengasumsikan perilaku connector yang belum didefinisikan.

---

## 15. Integration Testing

Sebelum melakukan release, pastikan integrasi berikut berjalan dengan benar.

### A. Pengujian Koneksi API

```bash
BASE=https://36.50.45.4.sslip.io/llm
KEY=<OLLAMA_API_KEY>
```

Pengujian tanpa API key:

```bash
curl -i $BASE/api/tags
```

Hasil yang diharapkan:

```text
401 Unauthorized
```

Pengujian menggunakan API key:

```bash
curl -H "Authorization: Bearer $KEY" \
  $BASE/api/tags
```

Hasil yang diharapkan:

```text
200 OK
```

### B. Pengujian Kemampuan Model

```bash
curl -H "Authorization: Bearer $KEY" \
  $BASE/api/show \
  -d '{"model":"qwen3.8:27b"}'
```

Hasil yang diharapkan:

Capabilities model mencakup `tools`.

### C. Pengujian Pembatasan Endpoint Admin

```bash
curl -i -X POST \
  -H "Authorization: Bearer $KEY" \
  $BASE/api/pull \
  -d '{"model":"x"}'
```

Hasil yang diharapkan:

```text
403 Forbidden
```

### D. Pengujian Streaming

Pastikan:

- Teks diterima secara bertahap.
- NDJSON berhasil di-decode.
- Tool call berhasil dideteksi.
- Respons akhir diterima.
- Koneksi terputus ditangani sebagai error.

### E. Pengujian Tool Calling

Gunakan pertanyaan berikut:

```text
TV mana yang sedang offline?
```

Perilaku yang diharapkan:

1. LLM meminta pemanggilan `list_devices`.
2. CMS memvalidasi arguments.
3. CMS mengeksekusi tool.
4. CMS mengirimkan hasil tool kembali ke LLM.
5. LLM menghasilkan jawaban akhir.

### F. Pengujian Performa

Request dengan satu kali tool call harus selesai dalam batas timeout CMS, yaitu 120 detik.

### G. Pengujian Keamanan

Pastikan:

- API key tidak muncul di log.
- Arguments tool yang tidak valid ditolak.
- Pengguna tanpa hak akses tidak dapat menjalankan tool.
- Operasi sensitif memerlukan konfirmasi.

---

## 16. Panduan Pengembangan untuk AI Coding Agent

Setiap kali mendapatkan tugas pengembangan pada proyek ini, ikuti tahapan berikut.

### Sebelum Menulis Kode

1. Periksa struktur direktori proyek.
2. Identifikasi framework dan arsitektur yang digunakan.
3. Periksa implementasi integrasi LLM yang sudah tersedia.
4. Periksa Agent Execution Loop.
5. Periksa registrasi dan eksekusi tools.
6. Periksa konfigurasi connector YAML.
7. Pahami sistem autentikasi dan otorisasi.
8. Gunakan kembali service dan pola implementasi yang sudah ada.

### Saat Menulis Kode

- Ikuti arsitektur proyek yang sudah ada.
- Gunakan pola penulisan kode yang konsisten.
- Buat implementasi sederhana dan mudah dipelihara.
- Hindari abstraksi yang tidak diperlukan.
- Hindari duplikasi fungsi.
- Pisahkan komunikasi LLM dari eksekusi tools.
- Tempatkan validasi keamanan di backend.
- Tangani error secara eksplisit.
- Gunakan konfigurasi untuk nilai yang dapat berubah.
- Pertahankan kompatibilitas dengan fitur yang sudah berjalan.

### Sebelum Menyelesaikan Tugas

1. Periksa seluruh file yang diubah.
2. Jalankan pengujian yang relevan.
3. Periksa penanganan error.
4. Periksa perilaku streaming.
5. Periksa tool calling.
6. Pastikan tidak ada secret yang terekspos.
7. Laporkan perubahan yang dilakukan.
8. Laporkan hasil pengujian dan keterbatasan yang masih ada.

### Hal yang Tidak Boleh Dilakukan

- Mengganti infrastruktur LLM.
- Mengubah model tanpa persetujuan.
- Mengubah `num_ctx` tanpa persetujuan.
- Mengekspos API key ke frontend.
- Mengizinkan eksekusi tools tanpa validasi.
- Menjalankan SQL langsung dari instruksi LLM.
- Melewati mekanisme otorisasi CMS.
- Membuat mekanisme retry tanpa batas.
- Mengasumsikan kemampuan API yang belum tersedia.
- Membuat spesifikasi connector yang tidak diketahui.

---

## 17. Sumber Acuan Implementasi

Gunakan urutan prioritas berikut ketika mengambil keputusan implementasi:

1. Source code proyek CMS AI yang sudah tersedia.
2. Arsitektur dan konvensi implementasi proyek.
3. Dokumen `AGENTS.md` ini.
4. Dokumentasi integrasi API LLM.

Jika terdapat perbedaan antara kebutuhan implementasi dan kemampuan API yang sebenarnya, jangan langsung membuat asumsi.

Identifikasi perbedaannya dan laporkan sebelum mengimplementasikan solusi alternatif.

---

## 18. Ekspektasi Perilaku AI Coding Agent

Bertindaklah sebagai Backend Engineer yang memahami pengembangan sistem AI terintegrasi.

Prioritaskan:

- Ketepatan implementasi.
- Keamanan aplikasi.
- Kemudahan pemeliharaan.
- Efisiensi penggunaan resource.
- Konsistensi proses eksekusi.
- Kompatibilitas dengan arsitektur CMS.

Tujuan utama adalah membangun CMS AI Agent yang mampu:

1. Berkomunikasi dengan LLM.
2. Memahami permintaan pengguna.
3. Memanggil tools yang telah terdaftar.
4. Mengeksekusi tools secara aman.
5. Mempertahankan konteks percakapan.
6. Mengelola riwayat chat.
7. Memberikan respons secara streaming ke frontend.

**Prinsip utama: Jangan melakukan over-engineering. Implementasikan hanya fitur yang benar-benar dibutuhkan oleh proyek dan didukung oleh kemampuan API yang tersedia.**

