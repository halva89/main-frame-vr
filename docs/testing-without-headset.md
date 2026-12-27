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

## Windows: Android-телефон через SteamVR

Телефон можно использовать как простой HMD через [iVRy Driver for SteamVR](https://store.steampowered.com/app/992490/iVRy_Driver_for_SteamVR/) и [приложение iVRy для Android](https://play.google.com/store/apps/details?id=com.mediator_software.ivry). У iVRy есть пробная версия; подключение возможно по USB или Wi-Fi. Для просмотра стереокартинки нужен держатель типа Cardboard. По описанию iVRy это путь для **Windows PC**; для Linux используйте Monado.

1. Установите SteamVR и драйвер iVRy на Windows PC, приложение iVRy — на Android-телефон.
2. Первый раз запустите драйвер кнопкой **Launch** в Steam, как требует его инструкция.
3. Подключите телефон по USB или Wi-Fi и проверьте, что SteamVR видит виртуальный HMD.
4. Выберите SteamVR как активный OpenXR runtime и выполните `cargo run -- --xr-info`.

Так можно проверить обнаружение HMD и XR-сессию. После реализации рендера — стереокартинку и вращение головы. Обычный телефон не даст полноценную проверку позиционного трекинга, контроллеров, задержки и удобства VR без дополнительного оборудования.
