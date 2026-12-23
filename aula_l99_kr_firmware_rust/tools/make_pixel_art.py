"""도트 테마의 자리 그림(직접 만든 몬스터)을 그린다: make_pixel_art.py <res/modern/pixel.png>

가로로 44×33 칸 11개, 순서는 `home::MENU`와 같다. Pillow가 필요하다.
"""
import sys
from PIL import Image, ImageDraw
import colorsys, math
W,H,K=44,33,8
LINE=(38,30,58)
def shade(c,t):
    """그늘은 보라 쪽, 빛은 노랑 쪽으로 색을 조금 돌린 네 단계"""
    h,l,s=colorsys.rgb_to_hls(*[v/255 for v in c])
    dh,dl=[(.035,-.30),(.018,-.14),(0,0),(-.015,.13)][t]
    if .1<h<.2: dh=-dh*1.6
    l=max(.08,min(.97,l+dl*(.6+.6*l)));return tuple(int(v*255) for v in colorsys.hls_to_rgb((h+dh)%1,l,s))
class Mon:
    def __init__(s): s.im=Image.new('RGBA',(W,H))
    def put(s,draw,col,flat=False,line=True,round_=6):
        big=Image.new('L',(W*K,H*K),0);draw(ImageDraw.Draw(big));m=big.resize((W,H),Image.BOX).load()
        on=lambda x,y:0<=x<W and 0<=y<H and m[x,y]>118
        pts=[(x,y) for y in range(H) for x in range(W) if on(x,y)];d={}
        for x,y in pts:
            r=1
            while r<round_ and all(on(x+int(round(r*math.cos(a*.524))),y+int(round(r*math.sin(a*.524)))) for a in range(12)): r+=1
            d[x,y]=r
        ht=lambda x,y:math.sqrt(max(0,1-(1-min(1,d.get((x,y),0)/round_))**2))
        for x,y in pts:
            edge=not all(on(x+a,y+b) for a,b in((1,0),(-1,0),(0,1),(0,-1)))
            if edge and line: c=shade(col,0);c=tuple(int(v*.55+w*.25) for v,w in zip(c,LINE))
            elif flat: c=col
            else:
                gx=sum(ht(x+i,y+j)-ht(x-i,y+j) for i in(1,2) for j in(-1,0,1))/6;gy=sum(ht(x+j,y+i)-ht(x+j,y-i) for i in(1,2) for j in(-1,0,1))/6
                v=gx*.8+gy*1.1;c=shade(col,3 if v>.24 else 2 if v>-.16 else 1 if v>-.42 else 0)
            s.im.putpixel((x,y),c+(255,))
        return s
    def e(s,x,y,rx,ry,col,**k): return s.put(lambda d:d.ellipse([(x-rx)*K,(y-ry)*K,(x+rx)*K,(y+ry)*K],fill=255),col,**k)
    def p(s,pts,col,**k): return s.put(lambda d:d.polygon([(x*K,y*K) for x,y in pts],fill=255),col,**k)
    def r(s,x,y,w,h,q,col,**k): return s.put(lambda d:d.rounded_rectangle([x*K,y*K,(x+w)*K-1,(y+h)*K-1],q*K,fill=255),col,**k)
    def l(s,pts,w,col,**k):
        def f(d):
            d.line([(x*K,y*K) for x,y in pts],fill=255,width=int(w*K),joint='curve')
            for x,y in(pts[0],pts[-1]):d.ellipse([(x-w/2)*K,(y-w/2)*K,(x+w/2)*K,(y+w/2)*K],fill=255)
        return s.put(f,col,**k)
    def px(s,col,*pts):
        for x,y in pts:
            if 0<=x<W and 0<=y<H: s.im.putpixel((x,y),col+(255,))
        return s
    def eye(s,x,y,iris=(60,44,90),h=4):
        """세로로 긴 눈: 어두운 테두리, 아래쪽 눈동자 색, 위쪽 반짝임"""
        for j in range(h):
            for i in range(3): s.px(LINE,(x+i,y+j))
        return s.px((255,255,255),(x,y),(x,y+1)).px(iris,(x+1,y+h-2),(x+2,y+h-2),(x+1,y+h-1))
    def smile(s,x,y,open_=False):
        s.px(LINE,(x,y),(x+1,y+1),(x+2,y+1),(x+3,y))
        if open_: s.px(LINE,(x+1,y),(x+2,y)).px((226,92,100),(x+1,y+1),(x+2,y+1)).px(LINE,(x+1,y+2),(x+2,y+2))
        return s
    def blush(s,x,y,c=(248,150,140)): return s.px(c,(x,y),(x+1,y))
    def done(s):
        o=s.im.copy();a=s.im.load()
        for y in range(H):
            for x in range(W):
                if not a[x,y][3] and any(0<=x+i<W and 0<=y+j<H and a[x+i,y+j][3] for i,j in((1,0),(-1,0),(0,1),(0,-1))): o.putpixel((x,y),LINE+(255,))
        return o
CR=(252,232,196)
def gearhog():      # 톱니 등을 진 고슴도치
    m=Mon();cx,cy=26,16
    for i in range(9):
        a=-3.5+i*.52;m.p([(cx+9*math.cos(a-.24),cy+9*math.sin(a-.24)),(cx+14.5*math.cos(a-.14),cy+14.5*math.sin(a-.14)),(cx+14.5*math.cos(a+.14),cy+14.5*math.sin(a+.14)),(cx+9*math.cos(a+.24),cy+9*math.sin(a+.24))],(132,146,178),round_=3)
    m.e(cx,cy+1,11.5,11.5,(150,164,196)).e(cx+3,cy-1,5,5,(108,120,156)).e(cx+3,cy-1,2.4,2.4,(250,204,80),round_=3)
    m.e(17,29,4,2.6,(206,140,96),round_=3).e(29,29,4,2.6,(206,140,96),round_=3)
    m.e(9.5,12,3,3,(206,140,96),round_=3).e(14,20,10,9,CR).e(5,22.5,2.6,2,(110,70,70),round_=3)
    return m.eye(9,16).eye(17,16).blush(8,22).blush(20,22).smile(11,22).done()
def screenbot():    # 화면 얼굴 로봇
    m=Mon();T=(72,190,176)
    m.l([(15,6),(11,1.8)],1.6,(120,130,160),round_=2).l([(29,6),(33,1.8)],1.6,(120,130,160),round_=2).e(10.5,2.4,2.2,2.2,(244,96,88),round_=3).e(33.5,2.4,2.2,2.2,(250,204,80),round_=3)
    m.l([(9,24),(4,21),(3,17)],3.4,T,round_=3).l([(35,24),(40,26)],3.4,T,round_=3)
    m.r(13,28,7,4.5,2,(54,108,132),round_=3).r(24,28,7,4.5,2,(54,108,132),round_=3)
    m.r(11,22,22,8,3,T).r(5,4,34,20,4,T).r(8,7,28,14,2,(36,52,96),flat=True)
    for x in(14,26):
        for j in range(5): m.px((140,240,255),(x,10+j),(x+1,10+j),(x+2,10+j))
        m.px((255,255,255),(x,10),(x,11))
    m.px((140,240,255),(19,16),(20,17),(21,17),(22,17),(23,16)).px((250,150,170),(11,16),(12,16),(31,16),(32,16)).px((92,120,176),(10,9),(11,9),(10,10))
    return m.e(22,26,2,2,(250,204,80),round_=3).done()
def firefly():      # 꽁무니가 빛나는 반딧불이
    m=Mon();B=(66,104,186)
    m.e(30,8,9,5,(206,238,252),round_=4).e(33,14,8,4,(182,222,246),round_=4)
    m.e(32,22,9,8.5,(255,216,72)).e(33,22.5,5,4.6,(255,246,176),line=False,flat=True)
    m.l([(27,17),(26,30)],2,(234,150,60),line=False,round_=2)
    m.e(22,22,7,7,B).l([(18,27),(17,31)],2.6,B,round_=2).l([(24,28),(25,31)],2.6,B,round_=2)
    m.l([(10,8),(7,3),(4,3)],1.6,B,round_=2).l([(17,7),(19,2),(22,2)],1.6,B,round_=2).e(4,3.4,2,2,(255,216,72),round_=3).e(22.4,2.6,2,2,(255,216,72),round_=3)
    m.e(14,16,10.5,9.5,B).e(12.5,18.5,7.5,6.2,CR)
    return m.eye(8,15).eye(15,15).blush(7,21).blush(17,21).smile(11,20,True).done()
def axolotl():      # 아가미를 펄럭이는 아홀로틀
    m=Mon();V=(164,124,226);Q=(250,124,170)
    m.p([(27,22),(36,12),(43,9),(41,20),(35,28),(28,30)],V).p([(37,12),(43,8),(42,18),(37,23)],Q,round_=3)
    m.e(27,25,9,6,V).e(20,30,3.4,2.4,V,round_=3).e(31,30,3.4,2.4,V,round_=3)
    for a,b in(((5,11),(1,5)),((4,15),(0.8,13)),((6,8),(6,2)),((25,11),(30,5)),((26,15),(31,13)),((24,8),(24,2))): m.l([a,b],3,Q,round_=2)
    m.e(15,16,12.5,9.5,V).e(15,20,8,4.4,(226,204,250),line=False)
    return m.eye(7,14).eye(20,14).blush(6,19,Q).blush(22,19,Q).smile(13,19,True).done()
def lensowl():      # 렌즈 눈 부엉이
    m=Mon();O=(236,142,74);D=(176,92,64)
    m.p([(12,9),(9,1),(19,6)],O,round_=3).p([(32,9),(35,1),(25,6)],O,round_=3)
    m.e(17,30.5,3.4,1.8,(250,204,80),round_=3).e(27,30.5,3.4,1.8,(250,204,80),round_=3)
    m.e(22,18,13,13,O).e(22,24,8,6.6,CR).e(9.5,20,3.6,8,D,round_=4).e(34.5,20,3.6,8,D,round_=4)
    for x in(18,22,26): m.px((226,170,120),(x-1,24),(x,25),(x+1,24))
    for x in(16,28): m.e(x,13,6.4,6.4,(236,238,246),round_=4).e(x,13,4.4,4.4,(70,80,120),round_=3).e(x,13,3.2,3.2,(74,170,236),flat=True,line=False).e(x,13,1.7,1.7,LINE,flat=True,line=False).px((255,255,255),(x-3,10),(x-2,10),(x-3,11),(x+1,14))
    return m.p([(20,16),(24,16),(22,21)],(250,204,80),round_=3).done()
def djbird():       # 헤드폰을 쓴 새
    m=Mon();B=(84,164,240);R=(240,84,92)
    m.p([(30,20),(42,13),(41,19),(43,22),(32,28)],B).l([(17,28),(17,31)],1.8,(244,160,70),round_=2).l([(25,28),(25,31)],1.8,(244,160,70),round_=2)
    m.e(21,18,13,12,B).e(18,23,8.5,6.4,(236,246,255)).p([(24,18),(36,19),(32,26),(26,25)],(54,120,206),round_=4)
    m.p([(19,6),(17,1),(22,3),(25,.6),(24,7)],B,round_=3)
    m.l([(9,14),(11,8),(17,5.4),(24,5.6),(30,9),(31.4,14)],2.6,R,round_=2).e(31,15.5,3.6,4.8,R,round_=4).e(8.8,15.5,2.8,4.6,R,round_=4)
    m.p([(12,17),(19,17),(15.5,22.5)],(250,196,70),round_=3).px(LINE,(14,19),(15,19),(16,19))
    m.eye(11,12).eye(19,12).blush(21,18)
    for x,y in((38,3),(3,6)): m.l([(x,y+4),(x,y),(x+3,y+1)],1.2,(250,204,80),line=False,flat=True).e(x-1,y+4.4,1.7,1.4,(250,204,80),line=False,flat=True)
    return m.done()
def shroomtrio():   # 키가 다른 버섯 삼형제
    m=Mon()
    def one(x,top,w,cap,n,by):
        m.r(x-w*.55,top+7,w*1.1,by-top-7,3,CR).put(lambda d:d.pieslice([(x-w)*K,top*K,(x+w)*K,(top+19)*K],180,360,fill=255),cap)
        for a,b,r in((-.5,6,1.5),(.35,4,1.9),(.1,8,1)): m.e(x+a*w,top+b,r,r*.9,(255,250,236),line=False,flat=True)
        y=top+12
        for q in(-3,2): m.px(LINE,(int(x+q),y),(int(x+q),y+1),(int(x+q),y+2),(int(x+q)+1,y),(int(x+q)+1,y+1),(int(x+q)+1,y+2)).px((255,255,255),(int(x+q),y))
        m.px(LINE,(int(x)-1,y+3),(int(x),y+4),(int(x)+1,y+3)) if n%2 else m.px(LINE,(int(x)-1,y+4),(int(x),y+4))
    one(22,1,10,(238,84,84),1,31);one(9,11,8,(92,180,232),2,32);one(35,11,8,(250,190,70),3,32)
    return m.done()
def scholarcat():   # 안경 쓴 고양이
    m=Mon();B=(108,132,206)
    m.l([(30,28),(38,27),(40,20),(37,15)],4,B,round_=3).e(37,15.5,2.6,2.6,(240,244,255),round_=3)
    m.e(22,26,9.5,6.4,B).e(21,27,5,4.4,(240,244,255),line=False).e(16,30.4,3.6,2,(240,244,255),round_=3).e(26,30.4,3.6,2,(240,244,255),round_=3)
    m.p([(8,12),(7,.8),(18,6)],B,round_=4).p([(34,12),(35,.8),(24,6)],B,round_=4).p([(10,8),(9.4,4),(14,6.4)],(250,160,180),line=False,flat=True).p([(32,8),(32.6,4),(28,6.4)],(250,160,180),line=False,flat=True)
    m.e(21,14,14,10,B).e(21,19,7,4.2,(240,244,255),line=False)
    for x in(13.5,28.5): m.e(x,13.5,5.6,5.2,(250,204,80),flat=True).e(x,13.5,4.3,4,(255,255,255),flat=True,line=False)
    m.px((214,160,50),(19,13),(20,12),(21,12),(22,12),(23,13)).eye(12,12,(70,150,120)).eye(27,12,(70,150,120)).px((236,110,130),(20,17),(21,17),(22,17)).px(LINE,(21,18),(19,20),(20,20),(21,19),(22,20),(23,20))
    return m.px((70,84,150),(20,5),(20,6),(17,5),(23,5),(23,6)).done()
def swifthare():    # 날개 귀 토끼
    m=Mon();G=(126,216,170);R=(240,84,92)
    m.l([(34,28),(41,26)],3.6,G,round_=3).e(33,20,3,3,(250,252,246),round_=3)
    m.e(26,23,8.5,6,G).l([(21,27),(15,31)],3.6,G,round_=3).l([(31,27),(38,31)],3.6,G,round_=3)
    m.p([(17,9),(24,1),(41,.8),(36,5),(39,6),(33,9),(35,11),(22,14)],(250,252,246),round_=4).p([(12,7),(13,.8),(22,.6),(19,8)],G,round_=4)
    m.p([(20,19),(33,15),(38,17),(34,19),(37,22),(22,23)],R,round_=3)
    m.e(14.5,15,9.5,8.6,G).e(12,18.5,6,4,(250,252,246),line=False).l([(8,22),(20,22)],2.8,R,round_=2)
    return m.eye(8,12,(190,70,60)).eye(16,12,(190,70,60)).px((236,110,130),(11,16),(12,16)).smile(10,18).blush(18,17).done()
def raincloud():    # 비를 내리는 구름
    m=Mon();C=(206,226,250)
    for x in(12,22,32): m.l([(x,27),(x-1.5,31)],2,(84,164,240),round_=2)
    m.e(11,18,8,7,C).e(33,18,8,7,C).e(22,13,12,11,C).r(6,17,32,8.5,4,C).e(36,7,5,5,(255,216,72),round_=4)
    return m.eye(16,13).eye(26,13).blush(14,19).blush(29,19).smile(20,19,True).done()
def pawblob():      # 손바닥 자국 모양 젤리
    m=Mon();P=(244,150,190);D=(214,96,150)
    for x,y in((9,11),(17,5.5),(27,5.5),(35,11)): m.e(x,y,4,4.8,D,round_=4)
    m.e(22,21,14,11,P).e(22,25,8,5,(255,214,230),line=False)
    return m.eye(14,17).eye(27,17).blush(12,22,D).blush(31,22,D).smile(20,22).done()

MENU=(gearhog,screenbot,firefly,axolotl,djbird,raincloud,lensowl,shroomtrio,scholarcat,pawblob,swifthare)
if __name__=='__main__':
    strip=Image.new('RGBA',(W*len(MENU),H))
    for i,draw in enumerate(MENU): strip.paste(draw(),(i*W,0))
    strip.save(sys.argv[1],optimize=True)
