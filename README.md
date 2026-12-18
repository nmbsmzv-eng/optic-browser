<div align="center">

# ◎ OPTIC Browser

**Ультралёгкий нативный браузер для Windows на Rust с контролем ОЗУ, плавными 60 FPS анимациями и темами оформления**

[![Language](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D6?logo=windows&logoColor=white)](#)
[![Engine](https://img.shields.io/badge/Engine-WebView2%20%2B%20Win32%20GDI%2B-58C4F6)](#)
[![RAM Budget](https://img.shields.io/badge/RAM%20Cap-%E2%89%A4%20500%20MB-4ADE80)](#)
[![Binary Size](https://img.shields.io/badge/Binary-~360%20KB-A78BFA)](#)

</div>

---

## О проекте

**OPTIC Browser** — нативный 64-битный веб-браузер для Windows, написанный на **Rust** без Electron, CEF, Qt и .NET CLR.  
Оболочка работает напрямую поверх **Win32 API** и **GDI+** (`~5.5 MB` RAM на хост-процесс), а рендеринг страниц выполняет системный **Microsoft Edge WebView2** с активным контроллером памяти **RamGuard**, сетевым блокировщиком трекеров и локальной стартовой страницей.

---

## Ключевые особенности

- **Жёсткий потолок ОЗУ (100 – 4000 МБ)** — встроенный `RamGuard` отслеживает суммарный Working Set всего дерева процессов (UI + WebView2) и удерживает его в пределах выбранного ползунком лимита через Win32 `SetProcessWorkingSetSizeEx`, автоматическую заморозку (`TrySuspend`) и выгрузку фоновых вкладок.
- **Нативный GDI+ интерфейс и 60 FPS анимации** — сглаженные закруглённые вкладки-капсулы, плавные hover-переходы, glow-подсветка адресной строки и живая шкала ОЗУ (таймер анимаций автоматически останавливается в простое — `0% CPU`).
- **12 встроенных тем + своя градиентная тема** — конструктор градиентной темы с радужной полосой, двумя пикерами, выбором тёмной/светлой основы и плавным кроссфейдом палитры окна и стартовой страницы.
- **Страница настроек (⚙)** — управление лимитом ОЗУ, оформлением, AdBlock, Lite-режимом и локальным DPI-прокси (работает только для вкладок браузера).
- **Локальная стартовая страница + DuckDuckGo** — открывается мгновенно с виртуального хоста `https://optic.local/startpage.html` без внешних скриптов. Включает строку поиска **DuckDuckGo** и закрепляемые плитки быстрого доступа (YouTube, GitHub, Wikipedia и любые пользовательские сайты с редактированием и удалением).
- **Быстрый YouTube и медиа** — аппаратное ускорение GPU (`--enable-quic`, `--enable-zero-copy`, `--enable-gpu-rasterization`), защита вкладок со звуком (`IsDocumentPlayingAudio`) от заморозки/выгрузки и YouTube-safe сетевой фильтр.
- **Встроенный AdBlock и Lite-режим** — блокировка рекламных и трекинговых доменов на уровне `WebResourceRequested` + опциональный `LITE`-режим (отключение картинок, видео и шрифтов одной кнопкой).

---

## Архитектура

| Модуль | Назначение |
|---|---|
| `src/main.rs` | Точка входа (`windows_subsystem = "windows"`), STA COM, DPI-awareness, инициализация `WebView2Environment` и цикла сообщений Win32 |
| `src/ui.rs` | Главный UI-контроллер, 60 FPS движок анимаций, вкладки, навигация, хоткеи и `RamGuard` |
| `src/gfx.rs` | Обёртка над `gdiplus.dll` (динамическая загрузка) для сглаженных капсул, градиентов и свечений |
| `src/theme.rs` | 5 цветовых палитр, RGB-интерполяция и JS-синхронизация со стартовой страницей |
| `src/memory.rs` | Обход дерева процессов (`CreateToolhelp32Snapshot`), подсчёт Working Set и ядерный лимит памяти |
| `src/tab.rs` | Жизненный цикл вкладок (`Active` / `Suspended` / `Discarded`), `optic.local`, защита аудио и авто-перезагрузка при сбое рендерера |
| `src/adblock.rs` | Сетевой фильтр трекеров/рекламы с белым списком медиа-инфраструктуры YouTube |
| `src/config.rs` | Загрузка и сохранение параметров `optic.ini`, генерация аргументов Chromium |
| `startpage.html` | Автономная локальная стартовая страница с DuckDuckGo и закрепляемыми плитками |

---

## Горячие клавиши

| Комбинация | Действие |
|---|---|
| `Ctrl + T` | Новая вкладка |
| `Ctrl + W` / Средний клик | Закрыть вкладку |
| `Ctrl + L` | Фокус на адресную строку |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Следующая / предыдущая вкладка |
| `F5` / `Ctrl + R` | Обновить страницу |
| `Ctrl + Shift + T` | Переключить тему оформления |
| `Ctrl + Shift + M` | Принудительно усыпить фоновые вкладки и сжать ОЗУ |

---

## Конфигурация (`optic.ini`)

Все параметры можно менять без пересборки в файле `optic.ini` рядом с `optic-browser.exe`:

```ini
HomeUrl=https://optic.local/startpage.html
SearchTemplate=https://duckduckgo.com/?q={0}
ThemeIndex=0
MaxRamBudgetMb=500
RendererProcessLimit=4
V8MaxOldSpaceMb=384
SuspendAfterSeconds=45
DiscardAfterSeconds=240
AutoTrimIntervalSeconds=30
AdBlockEnabledByDefault=true
LiteModeEnabledByDefault=false
DisableGpu=false
EnableLowEndDeviceMode=false
```

---

## Сборка и запуск

### Требования
- **Windows 10 / 11 (x64)** с предустановленным **Microsoft Edge WebView2 Runtime**
- **Rust** (`stable-x86_64-pc-windows-gnu` — не требует установки Visual Studio)

### Установка Rust и сборка
```powershell
# Установка Rust (если не установлен)
winget install Rustlang.Rustup
rustup default stable-x86_64-pc-windows-gnu

# Сборка релизного бинарника (~360 КБ, LTO + strip)
powershell -ExecutionPolicy Bypass -File ".\build.ps1"

# Запуск
Start-Process ".\dist\optic-browser.exe"
```

---

## Показатели (Windows 11 x64)

- **Размер бинарника:** ~359 КБ (`opt-level = "z"`, `lto = "fat"`, `panic = "abort"`, `strip = true`)
- **Потребление UI-хоста:** ~5.5 МБ Working Set
- **Суммарный лимит ОЗУ:** настраиваемый (`500 МБ` по умолчанию, до `100 МБ` в жёстком режиме через `optic.ini`)
