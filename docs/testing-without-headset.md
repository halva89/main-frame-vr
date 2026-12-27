# Проверка PC VR без гарнитуры

## Что можно проверить сейчас

```bash
cargo test
cargo run -- --check assets/main.mff
cargo run -- --xr-info
```

`--xr-info` проверяет активный OpenXR runtime, стереовиды, совместимость Vulkan, выбор GPU и создание XR-сессии. Изображение в гарнитуру пока не выводится. Первые две команды работают и без XR runtime; третьей нужен runtime с доступным настоящим или виртуальным HMD.

## Linux: виртуальная гарнитура Monado

Для разработки без оборудования лучше начать с [Monado](https://monado.freedesktop.org/getting-started.html). У него есть симулированная гарнитура; [документация Blender](https://developer.blender.org/docs/features/gpu/tools/monado/) описывает запуск Monado без HMD и окно с XR-выводом. Это подходит для проверки и отладки OpenXR на компьютере.

1. Установите Monado и OpenXR loader по инструкции для вашего дистрибутива.
2. Запустите `monado-service`. При необходимости укажите `XRT_COMPOSITOR_FORCE_XCB=1`, чтобы композитор открыл окно на обычном мониторе; [переменная описана Monado](https://monado.freedesktop.org/getting-started.html#environment-variables).
3. Если Monado не назначен системным OpenXR runtime, передайте путь к его runtime manifest: `XR_RUNTIME_JSON=/путь/к/openxr_monado.json cargo run -- --xr-info`.
4. Убедитесь, что команда печатает имя runtime, размеры двух видов, выбранный Vulkan GPU и `OpenXR session ready`.

На текущем компьютере проекта активный runtime не установлен: `--xr-info` завершается с `ERROR_RUNTIME_UNAVAILABLE`. Симулятор позволит пройти этот этап, но не заменит проверку задержки, удобства и трекинга на настоящем HMD.

## Linux + Android-телефон: PhoneVR и ALVR

Для этого Linux-ПК бесплатная связка — [PhoneVR v2.0.0-beta](https://github.com/PhoneVR-Developers/PhoneVR/releases/tag/v2.0.0-beta) на телефоне и [ALVR v20.8.0](https://github.com/alvr-org/ALVR/releases/tag/v20.8.0) на компьютере. PhoneVR указывает именно эту версию ALVR как совместимую; Linux поддерживается через ALVR частично. Собственный PhoneVR Server рассчитан на Windows, поэтому его ZIP на Linux не нужен. Потребуется телефон с Android 8+, гироскопом и сеть между ПК и телефоном. Для просмотра стереоизображения удобен держатель типа Cardboard.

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

Сейчас `main.frame vr` только проверяет XR-сессию и **не выводит сцену на телефон**. После добавления XR-кадров и стереорендера эта же связка пригодится для проверки картинки и вращения головы. Телефон не заменяет проверку контроллеров, позиционного трекинга и задержки на настоящем шлеме. Если на ноутбуке SteamVR/ALVR выбирает интегрированную графику вместо NVIDIA, см. [инструкции ALVR для гибридной графики Linux](https://github.com/alvr-org/ALVR/wiki/Linux-Troubleshooting).

## Windows: Android-телефон через SteamVR

Телефон можно использовать как простой HMD через [iVRy Driver for SteamVR](https://store.steampowered.com/app/992490/iVRy_Driver_for_SteamVR/) и [приложение iVRy для Android](https://play.google.com/store/apps/details?id=com.mediator_software.ivry). У iVRy есть пробная версия; подключение возможно по USB или Wi-Fi. Для просмотра стереокартинки нужен держатель типа Cardboard. По описанию iVRy это путь для **Windows PC**; для Linux используйте PhoneVR + ALVR выше или Monado для симуляции без телефона.

1. Установите SteamVR и драйвер iVRy на Windows PC, приложение iVRy — на Android-телефон.
2. Первый раз запустите драйвер кнопкой **Launch** в Steam, как требует его инструкция.
3. Подключите телефон по USB или Wi-Fi и проверьте, что SteamVR видит виртуальный HMD.
4. Выберите SteamVR как активный OpenXR runtime и выполните `cargo run -- --xr-info`.

Так можно проверить обнаружение HMD и XR-сессию. После реализации рендера — стереокартинку и вращение головы. Обычный телефон не даст полноценную проверку позиционного трекинга, контроллеров, задержки и удобства VR без дополнительного оборудования.
