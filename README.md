# Zapret Nova

[![Downloads](https://img.shields.io/github/downloads/IzlomVtapkah/zapret-nova/total?label=downloads&color=2ea44f)](../../releases)
[![Latest release](https://img.shields.io/github/v/release/IzlomVtapkah/zapret-nova?label=release&color=4c8eda)](../../releases/latest)
[![License](https://img.shields.io/badge/license-MIT-6b7280)](LICENSE)

<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/cf2c9669-2c11-4eff-b44c-7a66c4104b81" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/48873c83-50c5-4173-9c1f-f6e65d21b367" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/19deaecf-cdcf-4a7c-b944-b069295f2a8d" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/092735c4-cec1-450e-8de8-1e4ffe68b383" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/b23661d4-41fa-4a0f-a112-bda54267cff9" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/0ac6ecf1-b942-43d4-a0d8-2238f713067a" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/49ea1de6-72fb-4160-ac7d-52bc9eeef20b" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/ad2f478f-2ee1-41c0-9f85-197a388fa3e4" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/5bd9b9d1-de37-466c-a5d2-ea6133d29b1e" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/d00325a5-948f-4dd5-acae-32d0716daf17" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/eb0fe7be-3e4c-4ac2-97e9-de8c3b5c5ef7" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/206afbd8-2523-46c5-b750-2eb93b97426f" />






Простая и быстрая оболочка (GUI) для **[zapret](https://github.com/bol-van/zapret)** —
программы обхода блокировок сайтов. Включил кнопку — и всё работает. Движок не мой:
используются готовые сборки и стратегии от [Flowseal](https://github.com/Flowseal/zapret-discord-youtube),
они скачиваются автоматически.

## Возможности

- **Одна кнопка** — включить/выключить обход. Глобальная горячая клавиша (`Ctrl+Alt+Z`).
- **Стратегии** — готовый список, поиск, применение в клик. Можно добавить свои `.bat` и
  проверить их на реальных сайтах. Безопасный выбор: стратегия проверяется на доступность
  сайтов и сама откатывается на прежнюю, если интернет пропал.
- **Два движка на выбор** — классический `winws` и новый `winws2` (zapret2). Оба собираются
  из релизов [Flowseal](https://github.com/Flowseal/zapret-discord-youtube) (для `winws` — линия
  1.x, для `winws2` — 2.x). Переключаются в настройках, стратегии и автоподбор подстраиваются
  под выбранный движок.
- **Автоподбор** — сам проверяет стратегии, замеряет скорость и задержку и выбирает лучшую
  для твоего провайдера. Можно ориентироваться только на свои сайты.
- **Самовосстановление** — если сайты перестали открываться, приложение само перезапустит
  обход и при необходимости переключит стратегию. После обновления включённый обход
  возвращается автоматически.
- **Профили сети** — автоматическое переключение стратегии при подключении к другой сети.
- **Настоящая статистика** — наработка, запуски, перезапуски, сбои и график доступности.
- **Диагностика и журнал** — показывает, что сломано, живой лог `winws.exe`, проверку и
  починку движка, возраст списка IPSet (обновляется сам) и экспорт отчёта.
- **Помощник** — встроенный ИИ-чат по вашему API-ключу: объяснит диагностику и подскажет
  стратегию. Состояние приложения передаётся только по вашему действию, ключ остаётся локально.
- **Настройки** — язык (RU/EN), тёмная/светлая/системная тема, автозапуск, трей, IPSet,
  DNS-over-HTTPS и отключение IPv6, редактор `hosts`, резервная копия и сброс настроек.
- **Telegram-прокси** — встроенная установка и запуск [tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy),
  автоперезапуск при сбое.
- **Трей и компактный режим** — управление из трея (проверка обхода, автоподбор, текущая
  стратегия и время работы в подсказке), мини-окно поверх других окон.
- **Уведомления и обновления** — тосты Windows, центр обновлений для приложения, движка и
  Telegram-прокси, авто-проверка, проверка SHA-256 загрузок, откат на прошлую версию и
  установка с GitHub Releases.
- **Портативный режим** — все данные рядом с `.exe` (флаг `--portable` или файл `portable.txt`).
- Работает с одним запросом прав администратора за сессию. Есть режим службы (обход при
  загрузке Windows).

## Установка

1. Открой [**Releases**](../../releases/latest) и скачай **`Zapret.Nova_0.6.0_x64-setup.exe`**.
2. Запусти. Если Windows SmartScreen предупредит — **«Подробнее» → «Выполнить в любом случае»**.

Можно и без установки: скачай **`Zapret.Nova_0.6.0_x64_portable.exe`** и запускай откуда угодно.

Установить через **Winget** (манифесты лежат в `packaging/winget`, в официальный репозиторий
попадут после проверки PR):

```powershell
winget install --manifest packaging\winget\manifests\i\IzlomVtapkah\ZapretNova\0.6.0
```

**Нужно:** Windows 10/11 x64 и права администратора для включения обхода.

Сборки **не подписаны** — сертификата подписи кода нет, поэтому SmartScreen и антивирусы
могут ругаться на «неизвестного издателя».

## Авторы

Вся заслуга за обход блокировок — у авторов движка:

- **zapret** — [bol-van/zapret](https://github.com/bol-van/zapret)
- **zapret2** — [bol-van/zapret2](https://github.com/bol-van/zapret2)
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
