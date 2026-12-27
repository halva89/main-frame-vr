# Проверка PC VR без гарнитуры

## Что можно проверить сейчас

```bash
cargo test
cargo run -- --check assets/main.mff
cargo run -- --xr-info
cargo run -- --xr assets/main.mff --frames 120
```

`--xr-info` проверяет активный OpenXR runtime, стереовиды, совместимость Vulkan, выбор GPU и создание XR-сессии. `--xr` выводит геометрию, текстуры, освещение и тени в два глаза. Первые две команды работают без XR runtime; остальным нужен runtime с настоящим или виртуальным HMD.

## Linux: виртуальная гарнитура Monado

Для разработки без оборудования лучше начать с [Monado](https://monado.freedesktop.org/getting-started.html). У него есть симулированная гарнитура; [документация Blender](https://developer.blender.org/docs/features/gpu/tools/monado/) описывает запуск Monado без HMD и окно с XR-выводом. Это подходит для проверки и отладки OpenXR на компьютере.

1. Установите Monado и OpenXR loader по инструкции для вашего дистрибутива.
2. Запустите `monado-service`. При необходимости укажите `XRT_COMPOSITOR_FORCE_XCB=1`, чтобы композитор открыл окно на обычном мониторе; [переменная описана Monado](https://monado.freedesktop.org/getting-started.html#environment-variables).
3. Если Monado не назначен системным OpenXR runtime, передайте путь к его runtime manifest: `XR_RUNTIME_JSON=/путь/к/openxr_monado.json cargo run -- --xr-info`.
4. Убедитесь, что команда печатает имя runtime, размеры двух видов, выбранный Vulkan GPU и `OpenXR session ready`.

Системный OpenXR runtime на компьютере проекта не установлен. Локальная сборка Monado Phone ниже уже даёт симулированный HMD, если приложение на телефоне не подключено. Симулятор не заменит проверку задержки, удобства и трекинга на настоящем HMD.

## Linux + Android-телефон: Monado Phone

[Monado Phone v3.0.0](https://github.com/ttomf/monado-phone/releases/tag/v3.0.0) передаёт OpenXR-изображение с Linux на Android без SteamVR. Проект экспериментальный. Нужны Android 10+, ARCore и доступ к камере для 6DoF. На этом компьютере файлы находятся в `~/Downloads/main-frame-vr-phone-test/monado-phone-v3/`, APK уже установлен на подключённый Samsung. При необходимости повторной установки: `adb install -r ~/Downloads/main-frame-vr-phone-test/monado-phone-v3/MonadoPhone.apk`.

1. Подключите телефон и ПК к одной локальной сети. Если на телефоне включён Tailscale с exit node, добавьте **Monado Phone** в исключения **Tailscale → App split tunneling → Exclude apps** по [инструкции Tailscale](https://tailscale.com/docs/features/client/android-app-split-tunneling). Иначе multicast обнаружения может уйти в VPN. На ПК Tailscale можно оставить работающим: скрипт ниже направляет только подписку Monado на multicast через Wi-Fi. При использовании exit node включите на ПК доступ к локальной сети: `tailscale set --exit-node-allow-lan-access=true`.
2. Разрешите входящие пакеты **от текущего IP телефона** в UFW (подставьте адрес телефона из свойств Wi-Fi):

   ```bash
   sudo ufw allow in on wlan0 from АДРЕС_ТЕЛЕФОНА to any port 5500:5504 proto udp
   sudo ufw allow in on wlan0 from АДРЕС_ТЕЛЕФОНА to any port 5501 proto tcp
   ```

3. Установите GStreamer-плагин аппаратного кодирования `vah265enc`: на Arch Linux `sudo pacman -S gst-plugin-va`. Проверка: `gst-inspect-1.0 vah265enc`. Если плагин отсутствует, телефон может показывать только камеру, даже когда OpenXR-кадры успешно отправляются в Monado. На этом ПК плагин также доступен локально в `~/.cache/main-frame-vr/gst-va/`, и скрипт автоматически его подхватывает.
4. Откройте приложение **Monado Phone** на разблокированном телефоне. В терминале из корня репозитория запустите `./scripts/monado-phone.sh service` и оставьте терминал открытым. Скрипт создаёт корректный локальный OpenXR manifest и привязывает multicast к адресу `wlan0`; [в исходном коде Monado Phone](https://github.com/ttomf/monado-phone/blob/v3.0.0/src/xrt/drivers/phone/phone_net.c) подписка сделана через `INADDR_ANY`, что при Tailscale exit node выбирает VPN-интерфейс.
5. В другом терминале выполните `./scripts/monado-phone.sh probe`, затем `XR_RUNTIME_JSON=~/Downloads/main-frame-vr-phone-test/monado-phone-v3/openxr_monado-local.json cargo run -- --xr assets/main.mff --frames 120`. Если вместо телефона виден `Simulated HMD`, проверьте маршрут multicast на телефоне и перезапустите сервис после открытия приложения.

27 декабря 2026 года движок увидел `Phone HMD` и вывел 360 стереокадров на телефон. На нём появилась сцена; после привязки начальной позы и сглаживания трекинга тряска уменьшилась. В симулированном HMD Monado отдельно проверены текстуры и тени. Если Monado Phone показывает только камеру, проверьте наличие `vah265enc`; если после завершения короткого теста экран стал чёрным, запустите XR-сцену снова и смотрите во время выполнения команды. Не оставляйте телефон под длительной нагрузкой: он заметно нагревался при прежнем длинном тесте.

## Linux + Android-телефон: PhoneVR и ALVR

Экспериментальная бесплатная связка — [PhoneVR v2.0.0-beta](https://github.com/PhoneVR-Developers/PhoneVR/releases/tag/v2.0.0-beta) на телефоне и [ALVR v20.8.0](https://github.com/alvr-org/ALVR/releases/tag/v20.8.0) на компьютере. PhoneVR указывает именно эту версию ALVR как совместимую; Linux поддерживается через ALVR частично. **Современный SteamVR на Linux может падать с этой старой версией ALVR**: проблема с новыми версиями SteamVR обсуждается в [ALVR](https://github.com/alvr-org/ALVR/issues/3294) и [трекере SteamVR](https://github.com/ValveSoftware/SteamVR-for-Linux/issues/1066). Для надёжной проверки самого движка без шлема сначала используйте Monado выше. Собственный PhoneVR Server рассчитан на Windows, поэтому его ZIP на Linux не нужен. Потребуется телефон с Android 8+, гироскопом и сеть между ПК и телефоном. Для просмотра стереоизображения удобен держатель типа Cardboard.

На этом компьютере уже скачаны:

```text
~/Downloads/main-frame-vr-phone-test/PhoneVR-v2.0.0-beta.apk
~/Downloads/main-frame-vr-phone-test/alvr_streamer_linux/
```

1. Подключите телефон кабелем, включите в Android **Для разработчиков → Отладка по USB** и разрешите этому ПК доступ. Проверьте `adb devices`: устройство должно иметь статус `device`.
2. Установите приложение:

   ```bash
   adb install -r ~/Downloads/main-frame-vr-phone-test/PhoneVR-v2.0.0-beta.apk
   ```

   Если установка APK из файла на самом телефоне удобнее, перенесите его и разрешите установку из выбранного файлового менеджера.
3. Запустите `~/Downloads/main-frame-vr-phone-test/alvr_streamer_linux/bin/alvr_dashboard`. Пройдите мастер настройки ALVR, зарегистрируйте драйвер SteamVR и запустите SteamVR через ALVR. [Общий гайд ALVR](https://github.com/alvr-org/ALVR/wiki/Installation-guide) описывает шаги мастера.
4. Откройте PhoneVR на телефоне, выберите **ALVR**. Телефон и ПК должны быть в одной локальной сети; для первой попытки проще использовать Wi-Fi 5 ГГц. В панели ALVR на ПК найдите телефон в **Devices** и нажмите **Trust**. Проверьте, что SteamVR видит HMD.
5. Выберите SteamVR как активный OpenXR runtime, затем в репозитории выполните `cargo run -- --xr-info`. Успешная проверка напечатает `OpenXR session ready`.

Если SteamVR закрывается сразу после загрузки ALVR на ноутбуке с Intel + NVIDIA, проверьте, какой GPU указан в `~/.local/share/Steam/logs/vrcompositor.txt`. Для запуска SteamVR на NVIDIA добавьте в **Steam → SteamVR → Свойства → Общие → Параметры запуска**:

```text
__NV_PRIME_RENDER_OFFLOAD=1 __VK_LAYER_NV_optimus=NVIDIA_only __GLX_VENDOR_LIBRARY_NAME=nvidia %command%
```

Это рекомендуют [инструкции ALVR для гибридной графики Linux](https://github.com/alvr-org/ALVR/wiki/Linux-Troubleshooting). После перезапуска снова проверьте лог. Если SteamVR продолжает падать, не тратьте время на повторную настройку телефона: сначала нужно устранить несовместимость SteamVR/ALVR на ПК.

### Если PhoneVR пишет `searching the streamer`

1. Держите **ALVR Dashboard и SteamVR открытыми одновременно**. Пока `vrserver` не запущен, ALVR не слушает порт обнаружения и телефон будет продолжать поиск. Проверка на ПК: `ss -lunp | grep 9943`. [ALVR использует UDP 9943 для обнаружения](https://github.com/alvr-org/ALVR/wiki/How-ALVR-works).
2. Убедитесь, что телефон подключён к Wi-Fi той же локальной сети, что и ПК. На ПК адрес можно посмотреть командой `ip -4 addr show wlan0`; в Android — в свойствах подключённой сети. Отключите гостевую сеть и изоляцию клиентов на роутере, если они включены.
3. Когда телефон появится в **ALVR Dashboard → Devices → New devices**, нажмите **Trust**. Если его нет, проверьте, что брандмауэр пропускает входящие UDP 9943 и 9944. [Инструкция ALVR по подключению](https://github.com/alvr-org/ALVR/wiki/Troubleshooting) описывает эти проверки.

На компьютере проекта 27 декабря 2026 года адрес Wi-Fi был `192.168.1.107`, правила UFW для TCP/UDP 9943–9944 уже были добавлены. В момент проверки `vrserver` не работал, порт UDP 9943 не прослушивался, а SteamVR ранее падал в Vulkan-драйвере Intel. Поэтому сначала добейтесь устойчивой работы SteamVR на NVIDIA, затем проверяйте обнаружение телефона.

`main.frame vr` уже отправляет стереокадры в OpenXR runtime. Эта связка сможет проверить картинку и вращение головы, если SteamVR и ALVR на ПК работают стабильно. Телефон не заменяет проверку контроллеров, позиционного трекинга и задержки на настоящем шлеме.

## Windows: Android-телефон через SteamVR

Телефон можно использовать как простой HMD через [iVRy Driver for SteamVR](https://store.steampowered.com/app/992490/iVRy_Driver_for_SteamVR/) и [приложение iVRy для Android](https://play.google.com/store/apps/details?id=com.mediator_software.ivry). У iVRy есть пробная версия; подключение возможно по USB или Wi-Fi. Для просмотра стереокартинки нужен держатель типа Cardboard. По описанию iVRy это путь для **Windows PC**; для Linux используйте PhoneVR + ALVR выше или Monado для симуляции без телефона.

1. Установите SteamVR и драйвер iVRy на Windows PC, приложение iVRy — на Android-телефон.
2. Первый раз запустите драйвер кнопкой **Launch** в Steam, как требует его инструкция.
3. Подключите телефон по USB или Wi-Fi и проверьте, что SteamVR видит виртуальный HMD.
4. Выберите SteamVR как активный OpenXR runtime и выполните `cargo run -- --xr-info`.

Так можно проверить обнаружение HMD, XR-сессию, стереокартинку и вращение головы. Обычный телефон не даст полноценную проверку контроллеров, задержки и удобства VR без дополнительного оборудования.
