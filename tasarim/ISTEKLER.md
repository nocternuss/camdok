# Camdok istekleri

Görünümün kaynağı `taslak.html` (22 Aralık 2026'da onaylandı, sonra aşağıdaki eklerle güncellendi).

## Kısıtlar
- RAM: hedef 60 MB altı, her aşamada ölçülür. OpenTaskbar 171 MB, Muelle 40-107 MB ölçüldü.
- Bilgisayara derleme aracı kurulmaz; derleme gizli GitHub deposunda yapılır.
- NotchPixel'in kodu ya da görselleri kullanılmaz, panel sıfırdan yazılır.
- Başka programların pencere düğmelerine dokunulmaz.

## Muelle'den gelenler
Üst çubuk, çentik, müzik, yapay zekâ yüzdesi, raf, Launchpad, cin efekti, ayar paneli.

## Eklenecekler
1. Çentik: üzerine gelince sekmeli panel (müzik, siteler, bildirimler, raf, pano, araçlar, kontroller, kısayollar, ses, ayarlar).
2. Alt çubuk: OpenTaskbar görünümü. Büyüyen ikon komşularını yana iter, üst üste binmez. Öndeki uygulamanın altında çizgi, diğer açıkların altında nokta, bildirim sayısı.
3. Saat kutusu: mor değil siyah-beyaz cam. Ayarlar: renk (cam, siyah, beyaz), 12/24 saat, tarih, saniye.
4. Takvim: saate tıklayınca açılır, bugün beyaz daire, notlar (ayarlardan kapatılır).
5. Açılış ve kapanış efekti: uygulama çubuktan süzülerek açılır, kapanınca çubuğa döner. Ayarlardan kapatılır.
6. Sağ tık menüsü: üstte uygulamanın kendi kısayolları; altta gruplar, yeni pencere, yönetici olarak çalıştır, sabitle, küçült, pencereyi kapat, kırmızı "Görevi sonlandır".
7. Ok düğmesi: arka plan uygulamaları listesi (sabitle, kapat), Görev Yöneticisi, sistem tepsisi.
8. Kendi pencerelerimizde kırmızı, sarı, yeşil düğmeler.

## Aşamalar
1. Muelle'i değiştirmeden derle, RAM'i ölç.
2. Alt çubuk görünümü, ikon hareketi, saat, takvim, sağ tık menüsü, ok listesi.
3. Sekmeli çentik paneli.
4. Açılış ve kapanış efekti, kalan ayarlar.
