# Credits and component licensing

- This repository's project source: GPL-2.0-only; see LICENSE.
- Prior resource-format/localization research: https://github.com/softce/aula-l99-research and its README.ru.md. The Russian localization project is credited as the starting research reference; its language output is not shipped here. The location of the stock display image inside the manufacturer reset package comes from this research.
- Runtime protocol research reference: https://github.com/gavindi/Aula_L99_Linux . The normal-mode arbitrary-address experiment is not included in the application transport.
- Manufacturer display resources and original HFD ISP TOOL V1.31: AULA/its suppliers and Levetop-related tooling. Source-code GPL does not relicense manufacturer firmware, artwork or binaries. This repository does not include the original updater, its dependencies or the base display image; see README.md for the files to supply locally. It also does not include HFD_Code executable firmware or a modified fast updater. Existing notices embedded in vendor components remain intact.
- Qt and other vendor-supplied runtime DLLs retain their respective upstream licenses.

Only integrated display-resource modifications are intended. The keyboard MCU executable is not flashed by this project. This repository does not assert redistribution rights for vendor components beyond their applicable terms.
- Menu and header text in the redesigned screen artwork was rasterized from Noto Sans KR (SIL Open Font License 1.1); the font file is not included. Line icons are recolored from the manufacturer artwork and stay under the manufacturer's rights. The hardware-tested numpad code table and page-record layout were cross-checked with softce/aula-l99-research. Rust crates keep their own licenses, listed in `aula_l99_kr_firmware_rust/Cargo.lock`.
- Image/GIF upload packets, the clock, lighting, sleep/response, key-map and macro commands and flash slot addresses (`panel.rs`, `media.rs`, `keyboard.rs`, `keymap.rs`, `macros.rs`, including the PC status, weather and music bar fields) are based on the research and USB captures of gavindi/Aula_L99_Linux: https://github.com/gavindi/Aula_L99_Linux , GPL-2.0. The code was written anew in Rust.
- Weather data is requested at run time from Open-Meteo.com (CC BY 4.0) when the user selects a city; none is included here.
