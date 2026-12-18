# EXILE OS sul tuo telefono, con Claude

Non hai mai scritto codice? Va bene. EXILE OS è nato proprio così: una
persona che attacca i cavi e decide, e Claude (un'AI che scrive codice) che
scrive il codice. Questa guida ti porta da "ho un vecchio telefono nel
cassetto" a "il mio telefono va con EXILE OS".

**Quanto ci vuole:** un pomeriggio se qualcuno ha già fatto il tuo
telefono, giorni o settimane se nessuno l'ha fatto. Il codice lo fa Claude.
Tu attacchi il cavo, premi i tasti sul telefono e dici sì o no.

**Cosa può andare storto:** sbloccare un telefono può cancellarlo, e un
errore mentre si scrive nella sua memoria può lasciarlo senza avvio finché
non lo ripristini. Per questo il passo 2 (backup) non si salta, e Claude
deve chiederti il permesso prima di ogni comando che scrive sul telefono.

[English](PORT-WITH-CLAUDE.md)

---

## Cosa ti serve

- **Il telefono**, carico, con il suo cavo USB.
- **Un computer.** Per installare sui Lumia, Windows. Per il lavoro di
  porting, un computer con Linux: Ubuntu installato, oppure Ubuntu dentro
  Windows (WSL2). Claude ti guida a installare l'uno o l'altro.
- **Una microSD** da 16 GB o più (i Lumia avviano EXILE OS da lì).
- **Claude**, con [Claude Code](https://claude.com/claude-code): la versione
  di Claude che può eseguire comandi e modificare file sul tuo computer.
- **Un account GitHub** (gratis), per tenere il lavoro e compilare il
  sistema nel cloud: il tuo computer non deve compilare niente.

---

## Passo 1. Il tuo telefono può farcela?

Apri Claude e incolla questo, con il nome del tuo telefono:

```
Il mio telefono è un <marca e modello> (<codice modello, dall'etichetta
sotto la batteria o nelle Impostazioni>). Può far girare EXILE OS
(github.com/cheipstudio-cmyk/cheip-os)? Controlla: si può sbloccare il
bootloader, c'è un kernel Linux mainline per il suo chip o uno vicino,
lk2nd lo supporta, Nura (postmarketOS) lo elenca. Rispondi sì, forse o no,
e perché, con parole semplici.
```

| Risposta | Cosa vuol dire |
| --- | --- |
| **Già supportato** (nella [lista dispositivi](https://cheipstudio-cmyk.github.io/cheip-os/it/#devices) c'è Pronto) | Salta questa guida: usa l'[installer](https://cheipstudio-cmyk.github.io/cheip-os/it/install.html). |
| **Sì** | Stesso chip di un telefono supportato, o già con Linux mainline da qualche parte. Vai avanti. |
| **Forse** | Si può, ma è lungo. Vai avanti se hai pazienza. |
| **No** | Bootloader bloccato o nessun kernel mainline. Scegli un altro telefono, oppure [chiedilo](https://github.com/cheipstudio-cmyk/cheip-os/issues/new?template=device.yml) così si sa che interessa. |

---

## Passo 2. Backup del telefono (non saltarlo mai)

Chiedi a Claude:

```
Prima di toccare qualsiasi cosa: come faccio un backup completo del mio
<telefono> per poterlo sempre rimettere com'è oggi? Passo per passo, per
uno che non l'ha mai fatto.
```

- **Lumia:** WPInternals in modalità mass storage copia tutte le partizioni
  sul PC. Tieni quella cartella al sicuro, non sul telefono.
- **Android:** scarica il firmware originale del tuo modello esatto e salva
  foto e dati: lo sblocco cancella il telefono.

---

## Passo 3. Sblocca il bootloader

Il bootloader è il primo programma che parte quando accendi il telefono.
Bloccato, avvia solo il sistema del produttore. Sbloccato, avvia quello che
gli dai.

- **Lumia (Windows Phone):** lo sblocca WPInternals e Windows Phone resta
  sul telefono. La [pagina dell'installer](https://cheipstudio-cmyk.github.io/cheip-os/it/install.html)
  mostra ogni clic con le immagini; i passi sono gli stessi per 830, 640,
  640 XL e 735.
- **Android:** attiva le Opzioni sviluppatore, accendi *Sblocco OEM*, poi
  dal computer `fastboot flashing unlock` (o `fastboot oem unlock`). Alcuni
  produttori vogliono prima un codice dal loro sito (Motorola, Sony,
  Xiaomi). Chiedi a Claude: "Come sblocco il bootloader del mio <telefono>,
  passo per passo?"

---

## Passo 4. Il bootloader Cheip

Su quasi tutti questi telefoni Linux non parte direttamente dal bootloader
del produttore. In mezzo c'è un piccolo secondo bootloader: avvia Linux
dalla microSD o dalla memoria del telefono, e mostra un menu se tieni
premuto un tasto. EXILE OS usa [lk2nd](https://github.com/msm8916-mainline/lk2nd),
compilato dalle nostre release con una patch che legge la microSD
(`lk/cheip-sd.patch`).

| Il tuo telefono | Il bootloader Cheip | Come arriva sul telefono |
| --- | --- | --- |
| **Lumia 735, 830, 640, 640 XL** (Snapdragon 400) | BootShim + lk1st (lk2nd che parte direttamente), compilato da `release.yml` con il nome del tuo telefono | Lo copia l'installer accanto a Windows; Windows Phone continua a funzionare, EXILE OS parte dalla microSD |
| **Altri Lumia** (550, 650, 930, 950...) | Stessa idea, chip diverso: serve una sua build di lk2nd | La compila Claude nel tuo fork; l'installer funziona allo stesso modo |
| **Android con chip Qualcomm supportato da lk2nd** (Moto G 2013/2014/4G e molti altri) | lk2nd | `fastboot flash boot lk2nd.img` una volta; poi EXILE OS si installa dal fastboot di lk2nd |
| **Android con altri chip** | Nessuno: Linux parte dal bootloader del produttore | `fastboot flash boot boot.img` (il file lo prepara Claude) |

Per compilarlo per il tuo telefono, chiedi a Claude:

```
Compila il bootloader Cheip per il mio <telefono> (<nome in codice>,
<chip>): lk2nd (o lk1st per un Lumia) con lk/cheip-sd.patch del repo
cheip-os e il nome del device tree del mio telefono. Fallo in un workflow
GitHub Actions nel mio fork, così io scarico solo il risultato. Poi dimmi
esattamente come metterlo sul telefono, e chiedimi il permesso prima di
qualsiasi cosa che scrive sul telefono.
```

---

## Passo 5. Prepara Claude

1. Su GitHub apri [cheip-os](https://github.com/cheipstudio-cmyk/cheip-os)
   e premi **Fork**: hai la tua copia.
2. Installa [Claude Code](https://claude.com/claude-code) sul computer con
   Linux e aprilo in una cartella con dentro il tuo fork
   (`git clone https://github.com/<tu>/cheip-os`).
3. Crea accanto una cartella `<telefono>-dump` e mettici quello che Claude
   ti chiede nel prossimo messaggio. Non serve sapere cosa sono i file.
4. Incolla questo:

```
Leggi docs/PORTING.md, docs/PORT-WITH-CLAUDE.md e docs/OTA.md in questo
repo. Voglio portare EXILE OS sul mio <telefono> (<nome in codice>, <chip>).
Non ho mai scritto codice: spiegami ogni passo con parole semplici e dimmi
esattamente cosa cliccare o scrivere. Il backup è fatto e il bootloader è
sbloccato. Prima dimmi quali file raccogliere dal telefono in
../<telefono>-dump/ e come. Regole: chiedimi prima di ogni comando che
scrive sul telefono (fastboot flash, dd, qualsiasi cosa sulla sua
memoria); una modifica per riavvio; niente file del produttore su git; le
compilazioni girano su GitHub Actions nel mio fork.
```

---

## Passo 6. Lascialo lavorare

Da qui guida Claude. Un giro normale è così:

1. Claude legge i file del produttore per una parte (schermo, touch,
   Wi-Fi...).
2. Scrive la modifica e fa partire una compilazione su GitHub.
3. Ti dice cosa fare: scaricare, attaccare il cavo, riavviare il telefono.
4. Tu gli dici cosa vedi sul telefono (una foto aiuta), lui legge il log
   del telefono via cavo e corregge.

Le parti vanno in quest'ordine: schermo, touch, USB, batteria, Wi-Fi,
grafica, sensori, Bluetooth, audio, modem, fotocamera, sospensione
profonda. Il telefono lo usi molto prima della fine della lista.

**Le tue uniche regole:**

- Leggi cosa vuole eseguire Claude sul telefono prima di dire sì. Se c'è
  scritto *flash*, *erase*, *dd* o *format* e non te lo aspettavi, di' di no
  e chiedi perché.
- Tieni il backup fuori dal telefono.
- Se il telefono non si avvia più: niente panico, dillo a Claude. Il backup
  e il bootloader sbloccato lo rimettono sempre a posto.

---

## Passo 7. Condividilo

Quando il telefono si avvia in EXILE OS, chiedi a Claude:

```
Compila devices/<nome in codice>/device.json con cosa funziona e cosa no,
e apri una pull request su cheipstudio-cmyk/cheip-os.
```

Una volta accettata, il tuo telefono ha le build ufficiali, gli
aggiornamenti via aria e la sua pagina nell'installer. Chiunque abbia lo
stesso telefono lo installa in pochi clic.

---

## Bloccato?

- Chiedi a Claude: "Spiegami questo errore con parole semplici e cosa
  proviamo adesso."
- Apri una [issue](https://github.com/cheipstudio-cmyk/cheip-os/issues) con
  il log del telefono (`http://172.16.42.1/log.txt` mentre è sul cavo).
- La versione tecnica di questa guida è [PORTING.md](PORTING.md).

## Bloccato?

Chiedi nel [gruppo Telegram](https://t.me/cheipos): incolla cosa dicono Claude e il telefono, qualcuno ci è già passato.
