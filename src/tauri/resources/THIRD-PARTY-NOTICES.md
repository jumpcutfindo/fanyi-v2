# Third-party notices

Fanyi's native desktop runtime links or bundles these third-party components.

| Component                    | Use                                                 | License           | Source                                            |
| ---------------------------- | --------------------------------------------------- | ----------------- | ------------------------------------------------- |
| `ocr-rs` 2.4.1               | OCR pipeline wrapping PaddleOCR models on MNN       | Apache-2.0        | <https://github.com/zibo-chen/rust-paddle-ocr>    |
| MNN prebuilt (`dev` release) | CPU inference runtime, statically linked            | Apache-2.0        | <https://github.com/alibaba/MNN>                  |
| PaddleOCR PP-OCRv6 small     | Text detection/recognition models and character set | Apache-2.0        | <https://github.com/PaddlePaddle/PaddleOCR>       |
| `jieba-rs` 0.12.1            | Chinese word segmentation with embedded dictionary  | MIT               | <https://github.com/messense/jieba-rs>            |
| `pinyin_pro` 3.29.4          | Numeric-to-tone-mark pinyin conversion              | MIT               | <https://github.com/argsno/pinyin-pro-rust>       |
| `frizbee` 0.13.0             | Fuzzy dictionary search                             | MIT               | <https://github.com/saghen/frizbee>               |
| `tauri-plugin-log` 2.10.2    | File and stdout logging                             | MIT               | <https://github.com/tauri-apps/plugins-workspace> |
| `log` 0.4.35                 | Rust logging facade used by the Tauri host          | MIT               | <https://github.com/rust-lang/log>                |
| `reqwest` 0.13.5             | HTTPS client for word-details lookup                | MIT OR Apache-2.0 | <https://github.com/seanmonstar/reqwest>          |
| `native-tls` 0.2.18          | Platform TLS for the word-details HTTPS client      | MIT OR Apache-2.0 | <https://github.com/sfackler/rust-native-tls>     |

The full license texts are shipped in [`licenses/`](./licenses/):

- [`LICENSE-APACHE-2.0.txt`](./licenses/LICENSE-APACHE-2.0.txt) covers
  `ocr-rs`, MNN, and the PaddleOCR PP-OCRv6 small models and character set,
  and the Apache-2.0 option for `reqwest` and `native-tls`.
- [`LICENSE-MIT-jieba-rs.txt`](./licenses/LICENSE-MIT-jieba-rs.txt) covers
  `jieba-rs`.
- [`LICENSE-MIT-pinyin_pro.txt`](./licenses/LICENSE-MIT-pinyin_pro.txt) covers
  `pinyin_pro`.
- [`LICENSE-MIT-frizbee.txt`](./licenses/LICENSE-MIT-frizbee.txt) covers
  `frizbee`.
- [`LICENSE-MIT-tauri-plugin-log.txt`](./licenses/LICENSE-MIT-tauri-plugin-log.txt)
  covers `tauri-plugin-log`.
- [`LICENSE-MIT-log.txt`](./licenses/LICENSE-MIT-log.txt) covers `log`.

The PP-OCRv6 small models and character set are downloaded by
`scripts/provision-rust.mjs` and verified against pinned SHA-256 values
recorded in the source repository. The MNN archive is extracted into the
source repository's local Rust build cache.
