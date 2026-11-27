# Zapret Nova

Простая и быстрая оболочка (GUI) для **[zapret](https://github.com/bol-van/zapret)** —
программы обхода блокировок сайтов. Включил кнопку — и всё работает. Движок не мой:
используются готовые сборки и стратегии от [Flowseal](https://github.com/Flowseal/zapret-discord-youtube),
они скачиваются автоматически.

## Возможности

- **Одна кнопка** — включить/выключить обход.
- **Стратегии** — готовый список, поиск, применение в клик. Можно добавить свои `.bat` и
  проверить их на реальных сайтах.
- **Автоподбор** — сам проверяет стратегии и выбирает лучшую для твоего провайдера.
- **Диагностика и журнал** — показывает, что сломано, и живой лог `winws.exe`.
- **Настройки** — язык (RU/EN), тёмная/светлая тема, автозапуск, трей, IPSet, редактор `hosts`.
- **Telegram-прокси** — встроенная установка и запуск [tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy).
- **Трей** — управление прямо из трея Windows.
- Работает с одним запросом прав администратора за сессию. Есть режим службы (обход при
  загрузке Windows).

## Установка

1. Открой [**Releases**](../../releases/latest) и скачай **`Zapret Nova_0.1.0_x64-setup.exe`**.
2. Запусти. Если Windows SmartScreen предупредит — **«Подробнее» → «Выполнить в любом случае»**.

Можно и без установки: скачай **`zapret-nova.exe`** (portable) и запускай откуда угодно.

**Нужно:** Windows 10/11 x64 и права администратора для включения обхода.

## Авторы

Вся заслуга за обход блокировок — у авторов движка:

- **zapret** — [bol-van/zapret](https://github.com/bol-van/zapret)
- **Сборки и стратегии для Windows** — [Flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)
- **Telegram-прокси** — [Flowseal/tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy) (MIT)

Сам zapret в релиз не входит — приложение качает его с официального источника.

## Сборка из исходников

```powershell
npm install
npm run tauri build   # готовый установщик в src-tauri\target\release\bundle\nsis\
```

Нужны Node.js и Rust. Для разработки — `npm run tauri dev`.
