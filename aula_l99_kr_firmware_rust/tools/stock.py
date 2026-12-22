"""제조사 초기화 패키지(L99 reset firmware 2026.5.25.zip)에서 원본 화면 파일을 꺼낸다. 안의 프로그램은 실행하지 않는다.

사용: python stock.py <초기화 패키지.zip> <assets/stock-screen.zip>
화면 파일의 위치는 softce/aula-l99-research의 조사 결과이고, 꺼낸 내용은 SHA-256으로 확인한다.
"""
import hashlib, struct, sys, zipfile

SHA = '4cb3fa5c77eea973a2b62ca61873f071692694f4c9a1832507fe2c8c9ba582b4'
AT, SIZE, INSTALLER = 0x3FDD1B4, 127_599_044, 194_946_048
NAME = 'UartTFT-II_Flash.bin'
# src/modern.rs와 같은 값: 그림 표를 빈 공간으로 옮기고 언어마다 14칸을 늘린다.
TABLE_AT, OLD_COUNT, COUNT = 0xA40000, 569, 569 + 14


def prepared(path):
    """그림 표를 옮긴 화면. 메뉴 그림은 이 위에서 바꾼다."""
    with zipfile.ZipFile(path) as z: data = bytearray(z.read(NAME))
    assert hashlib.sha256(data).hexdigest() == SHA, '제조사 원본 화면이 아닙니다.'
    old, count = struct.unpack_from('<II', data, 0x30); assert count == OLD_COUNT
    assert not any(data[TABLE_AT:0xB00000])
    for bank in range(2):
        rows = data[old + bank * count * 12:old + (bank + 1) * count * 12]; at = TABLE_AT + bank * COUNT * 12; data[at:at + len(rows)] = rows
    struct.pack_into('<II', data, 0x30, TABLE_AT, COUNT)
    return data


if __name__ == '__main__':
    with zipfile.ZipFile(sys.argv[1]) as z:
        installer, = (i for i in z.infolist() if i.file_size == INSTALLER)
        with z.open(installer) as f: f.seek(AT); data = f.read(SIZE)
    assert hashlib.sha256(data).hexdigest() == SHA, '알고 있는 초기화 패키지가 아닙니다.'
    info = zipfile.ZipInfo(NAME, (2026, 1, 1, 0, 0, 0)); info.compress_type = zipfile.ZIP_DEFLATED
    with zipfile.ZipFile(sys.argv[2], 'w') as z: z.writestr(info, data, compresslevel=9)
    print('OK', sys.argv[2])
