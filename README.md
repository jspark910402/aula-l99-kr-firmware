# L99 KR Firmware With RUST

독거미 AULA L99 키보드 화면을 한글화하고 바로가기 버튼을 더하는 Windows 프로그램입니다. 비공식 프로젝트이며 AULA와 제휴하지 않습니다.

프로그램과 사용법은 [`aula_l99_kr_firmware_rust/`](aula_l99_kr_firmware_rust/README.md)에 있습니다.

## 필요한 제조사 파일

재배포 권리가 불분명한 다음 두 가지는 이 저장소에 없습니다. 없으면 키보드 화면에 적용하기, 화면 파일 테스트(`aula_l99_kr_firmware_rust/tests/image.rs`), 포터블 폴더 만들기가 되지 않습니다.

| 넣을 위치 | 내용 | SHA-256 |
|---|---|---|
| `aula_l99_kr_firmware_rust/assets/stock-screen.zip` | 제조사 원본 화면. 아래 방법으로 만듭니다. | 안의 `UartTFT-II_Flash.bin`: `4cb3fa5c77eea973a2b62ca61873f071692694f4c9a1832507fe2c8c9ba582b4` |
| `aula_l99_kr_firmware_rust/vendor/` | 제조사 기본 업데이터 1.31과 Qt DLL 전체 | `HFD_ISP_TOOL_V1.31.exe`: `140efddf2fbb76aa172fdc524630917714efb9249f37edeccc6c07ad58901e41` |

원본 화면은 aulastar.com의 L99 초기화 패키지(`L99 reset firmware 2026.5.25.zip`)에서 꺼냅니다. 패키지 안의 프로그램은 실행하지 않습니다. `aula_l99_kr_firmware_rust` 폴더에서:

```powershell
python tools/stock.py "<받은 초기화 패키지.zip>" assets/stock-screen.zip
```

업데이터는 이미 가지고 있는 파일을 위 위치에 넣으세요. 프로그램은 사용하기 전에 두 해시를 확인합니다.

## 라이선스

소스 코드는 [GPL-2.0-only](LICENSE)입니다. 제조사 리소스, 글꼴, 참고한 프로젝트는 [THIRD_PARTY.md](THIRD_PARTY.md)를 보세요.
