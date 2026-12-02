# Zapret Nova
 <img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/f7fba339-a102-4e0a-b84b-c3dc42890377" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/180b38ea-20df-4f65-a086-030b8e2b6e7f" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/514650a5-ea13-4113-93d4-6e96eefc908b" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/2cf5f6f9-a5b6-4610-a28d-f9ea87fb165c" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/d0417d01-77f6-4b89-a700-582d6a727fd7" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/7607fecb-cb9b-4205-bf31-951765cb5193" />
<img width="1202" height="852" alt="image" src="https://github.com/user-attachments/assets/98e0e827-8959-4a86-9f0f-2e99182d0175" />





Простая и быстрая оболочка (GUI) для **[zapret](https://github.com/bol-van/zapret)** —
программы обхода блокировок сайтов. Включил кнопку — и всё работает. Движок не мой:
используются готовые сборки и стратегии от [Flowseal](https://github.com/Flowseal/zapret-discord-youtube),
они скачиваются автоматически.

## Возможности

- **Одна кнопка** — включить/выключить обход. Глобальная горячая клавиша (`Ctrl+Alt+Z`).
- **Стратегии** — готовый список, поиск, применение в клик. Можно добавить свои `.bat` и
  проверить их на реальных сайтах. Безопасный выбор: стратегия проверяется на доступность
  сайтов и сама откатывается на прежнюю, если интернет пропал.
- **Два движка на выбор** — классический `winws` (сборки Flowseal) и новый
  **[zapret2](https://github.com/bol-van/zapret2)** (`winws2`). Переключаются в настройках,
  стратегии и автоподбор подстраиваются под выбранный движок.
- **Автоподбор** — сам проверяет стратегии, замеряет скорость и задержку и выбирает лучшую
  для твоего провайдера. Можно ориентироваться только на свои сайты.
- **Самовосстановление** — если сайты перестали открываться, приложение само перезапустит
  обход и при необходимости переключит стратегию. После обновления включённый обход
  возвращается автоматически.
- **Профили сети** — автоматическое переключение стратегии при подключении к другой сети.
- **Настоящая статистика** — наработка, запуски, перезапуски, сбои и график доступности.
- **Диагностика и журнал** — показывает, что сломано, живой лог `winws.exe` и экспорт отчёта.
- **Настройки** — язык (RU/EN), тёмная/светлая/системная тема, автозапуск, трей, IPSet,
  DNS-over-HTTPS и отключение IPv6, редактор `hosts`, резервная копия и сброс настроек.
- **Telegram-прокси** — встроенная установка и запуск [tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy).
- **Трей и компактный режим** — управление из трея (проверка обхода, автоподбор, текущая
  стратегия и время работы в подсказке), мини-окно поверх других окон.
- **Уведомления и обновления** — тосты Windows, центр обновлений для приложения, движка и
  Telegram-прокси, авто-проверка, проверка SHA-256 загрузок, откат на прошлую версию и
  установка с GitHub Releases.
- **Портативный режим** — все данные рядом с `.exe` (флаг `--portable` или файл `portable.txt`).
- Работает с одним запросом прав администратора за сессию. Есть режим службы (обход при
  загрузке Windows).

## Установка

1. Открой [**Releases**](../../releases/latest) и скачай **`Zapret.Nova_0.4.3_x64-setup.exe`**.
2. Запусти. Если Windows SmartScreen предупредит — **«Подробнее» → «Выполнить в любом случае»**.

Можно и без установки: скачай **`Zapret.Nova_0.4.3_x64_portable.exe`** и запускай откуда угодно.

Установить через **Winget** (манифесты лежат в `packaging/winget`, в официальный репозиторий
попадут после проверки PR):

```powershell
winget install --manifest packaging\winget\manifests\i\IzlomVtapkah\ZapretNova\0.4.3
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
