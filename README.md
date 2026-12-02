# Голосовий ввід (Voice Input)

Диктування в будь-яку програму Windows: затисни **правий Ctrl**, говори, відпусти — текст з'явиться там,
де стоїть курсор. Розпізнавання повністю локальне: [whisper.cpp](https://github.com/ggml-org/whisper.cpp)
(модель large-v3-turbo q5) через [whisper-rs](https://github.com/tazz4843/whisper-rs).

- іконка в треї: лівий клік — увімкнути/вимкнути, правий — меню (чистка через LLM, автозапуск, налаштування, журнал);
- колір іконки показує стан: синій — готово, червоний — запис, бурштиновий — розпізнавання, сірий — вимкнено;
- комбінації з Ctrl (Ctrl+C тощо) диктування не запускають; в іграх і відео на весь екран програма мовчить;
- англійські терміни пишуться латиницею (`english_terms`), є словник замін (`replacements`);
- адаптивний словник: якщо LLM тричі однаково виправляє слово, заміна запам'ятовується назавжди;
  рідкісні слова (латиниця, назви, моделі) самі потрапляють у підказку Whisper і «забуваються», якщо їх не вживати
  (`learned.json`, меню трея → «Вивчені слова…»);
- приватність: у журнал пишуться лише час і кількість слів (повний текст — опція `log_text`);
- необов'язкова чистка тексту (розділові знаки, «еее») через LM Studio — лише якщо модель там уже завантажена;
- у простої ~5 МБ RAM; GPU-бібліотеки й модель вантажаться лише під час диктування і вивантажуються після простою.

## Встановлення

З [Releases](../../releases) — один із трьох інсталяторів (модель уже всередині, інтернет не потрібен):

| Інсталятор | Для кого | Швидкість (фраза ~5 с) |
|---|---|---|
| `VoiceInput-*-NVIDIA-Setup.exe` | GeForce GTX 16 / RTX 20–50 (CUDA) | ~0,5 с |
| `VoiceInput-*-AMD-Setup.exe` | AMD Radeon, Intel Arc та інші з Vulkan | ~0,5–1 с |
| `VoiceInput-*-Universal-Setup.exe` | будь-який ПК, лише процесор | 2–4 с |

Встановлюється для поточного користувача, без прав адміністратора.
Налаштування: `%APPDATA%\VoiceInput\voice-input.json` (опис — у `installer/README.txt`).

## Збірка

Потрібні: Rust, MSVC Build Tools, CMake, LLVM (libclang), Inno Setup 6;
для NVIDIA — CUDA Toolkit 13, для AMD — Vulkan SDK.

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-all.ps1              # усі три
powershell -ExecutionPolicy Bypass -File installer\build-all.ps1 -Only AMD    # один
```

Інсталятори з'являються в `release\`. Модель береться з `ModelFile` у `installer\voice-input.iss`
(завантажити: `ggml-large-v3-turbo-q5_0.bin` з huggingface.co/ggerganov/whisper.cpp).

Перевірка без мікрофона: `voice-input.exe test файл.wav [мова]`.
Портативний режим: поклади `voice-input.json` (або порожній файл `portable`) поруч з exe.

## Ліцензія та юридичне
- Умови використання для кінцевих користувачів — [installer/EULA.txt](installer/EULA.txt) (показується в інсталяторі).
  Вона потрібна ще й тому, що інсталятор вкладає NVIDIA CUDA Runtime і Microsoft VC++ Runtime: їхні ліцензії
  на розповсюдження вимагають, щоб умови для користувача захищали їхніх власників не менше.
- Сторонні компоненти — [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). Згенеровано з `cargo metadata`;
  після оновлення залежностей перегенеруй цей файл.
- Конфіденційність — [installer/PRIVACY.txt](installer/PRIVACY.txt). Зміни — [CHANGELOG.md](CHANGELOG.md).
- Вихідний код: усі права захищено (не публікується).
