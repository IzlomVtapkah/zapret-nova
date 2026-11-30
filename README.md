# Zapret Nova
 

<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/9bc2629e-3a37-4986-b575-a0665125bf26" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/d6cafbc8-e7ff-4188-85d5-c18003ae268d" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/d549c78d-fefc-45c9-bb49-05f5d7bc8f05" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/0f7c464a-a9a9-4222-a35e-5308db33eb5e" />



Простая и быстрая оболочка (GUI) для **[zapret](https://github.com/bol-van/zapret)** —
программы обхода блокировок сайтов. Включил кнопку — и всё работает. Движок не мой:
используются готовые сборки и стратегии от [Flowseal](https://github.com/Flowseal/zapret-discord-youtube),
они скачиваются автоматически.

## Возможности

- **Одна кнопка** — включить/выключить обход. Глобальная горячая клавиша (`Ctrl+Alt+Z`).
- **Стратегии** — готовый список, поиск, применение в клик. Можно добавить свои `.bat` и
  проверить их на реальных сайтах.
- **Автоподбор** — сам проверяет стратегии и выбирает лучшую для твоего провайдера.
- **Самовосстановление** — если сайты перестали открываться, приложение само перезапустит
  обход и при необходимости переключит стратегию.
- **Профили сети** — автоматическое переключение стратегии при подключении к другой сети.
- **Настоящая статистика** — наработка, запуски, перезапуски, сбои и график доступности.
- **Диагностика и журнал** — показывает, что сломано, живой лог `winws.exe` и экспорт отчёта.
- **Настройки** — язык (RU/EN), тёмная/светлая/системная тема, автозапуск, трей, IPSet,
  редактор `hosts`, резервная копия и сброс настроек.
- **Telegram-прокси** — встроенная установка и запуск [tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy).
- **Трей и компактный режим** — управление из трея, мини-окно поверх других окон.
- **Уведомления и автообновление** — тосты Windows и обновление приложения с GitHub Releases.
- Работает с одним запросом прав администратора за сессию. Есть режим службы (обход при
  загрузке Windows).

## Установка

1. Открой [**Releases**](../../releases/latest) и скачай **`Zapret.Nova_0.2.8_x64-setup.exe`**.
2. Запусти. Если Windows SmartScreen предупредит — **«Подробнее» → «Выполнить в любом случае»**.

Можно и без установки: скачай **`Zapret.Nova_0.2.8_x64_portable.exe`** и запускай откуда угодно.

Установить через **Winget** (манифесты лежат в `packaging/winget`, в официальный репозиторий
попадут после проверки PR):

```powershell
winget install --manifest packaging\winget\manifests\i\IzlomVtapkah\ZapretNova\0.2.8
```

**Нужно:** Windows 10/11 x64 и права администратора для включения обхода.

Сборки **не подписаны** — сертификата подписи кода нет, поэтому SmartScreen и антивирусы
могут ругаться на «неизвестного издателя».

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
Тесты: `cd src-tauri; cargo test`. CI и релизная сборка — в `.github/workflows`.
