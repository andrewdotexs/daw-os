# Rapporto della Fase 1

- **Che cos'è**: il rapporto di chiusura della Fase 1, «audio minimo senza interfaccia», chiesto dal [piano della fase](../../fasi/fase-1/00-piano-della-fase-1.md) al passo P1.11. Dice che cosa è stato costruito e misurato, su quale configurazione, con quale esito sui nove criteri, e che cosa resta aperto per la Fase 2.
- **Macchina**: il 285K (ASUS ROG STRIX Z890-I, Intel Core Ultra 9 285K, 64 GB), con la Focusrite Scarlett 18i20 di quarta generazione; la scheda della macchina è in [hardware-285k.md](../../fasi/fase-0/hardware-285k.md).
- **Date**: la fase è andata dal 21 novembre al 1° dicembre 2026; la campagna di misura dal 28 novembre al 1° dicembre.
- **Stato**: definitivo, **rivisto il 2 dicembre 2026** sulla nota dell'utente che elenca ciò che il prompt della fase chiedeva di riportare (criteri con la numerazione del prompt, scostamenti, domande, frequenze non misurate). Redatto il 1° dicembre 2026; la fase è chiusa con l'etichetta `fase-1` sul commit `c2c2771` di `main`. Nota successiva alla chiusura (2 dicembre 2026): il punto aperto A-43, l'obiettivo dei 20 µs, che la versione etichettata elencava tra gli aperti con la proposta di chiuderlo, è stato chiuso dall'utente.

Le etichette sono quelle del documento 0: _(verificato)_ per ciò che è misurato o letto nei dati, _(stima)_ per ciò che è calcolato da altri numeri, _(ipotesi)_ e _(da verificare)_ per ciò che è supposto. Dove non c'è etichetta, il numero è letto dai file delle misure.

## 1. Esito

**La piattaforma della Fase 0 regge il motore.** `dawos-engine` ha tenuto la scheda audio per 24 ore sotto carico senza un xrun e senza un campione fuori posto, con la latenza di andata e ritorno sotto i 10 ms a tutte le frequenze.

| Criterio | Che cosa chiede il prompt della fase | Esito | Dove |
| --- | --- | --- | --- |
| 1 | Cento calibrazioni della latenza in loopback a 48, 96 e 192 kHz: sotto i 10 ms, ripetibili entro un campione | **Raggiunto** sulla quarta generazione con `iso_asap`, con tre scostamenti decisi dall'utente (sezioni 5 e 13) | P1.5, P1.12c, P1.8 |
| 2 | 24 ore senza xrun | **Raggiunto**: 0 xrun; margine minimo 781,53 µs su 2000, distribuzione nella sezione 4 | P1.10b |
| 3 | Un'ora a 48 e una a 192 kHz | **Raggiunto**: 0 xrun in tutte e due | P1.10a |
| 4 | Risveglio sotto i 50 µs, i casi sopra i 20 classificati | **Raggiunto**: 18,68 µs. Nessun ciclo sopra i 20 µs, quindi nulla da classificare; il punto aperto A-43 (l'obiettivo dei 20 µs) è chiuso | P1.10 |
| 5 | Zero chiamate di sistema nel calcolo e nessun ingresso nel kernel non documentato | **Raggiunto**: 0 chiamate in 172,8 milioni di cicli, fatto rispettare dal motore; 32 ingressi non richiesti, ognuno con la sua causa (sezione 8) | P1.6d, P1.10 |
| 6 | Al massimo due chiamate di sistema nell'attesa; la protezione di K-04 | **Raggiunto**: una o due per ciclo; prova d'urto cinque casi su cinque, con periodi di 2 ms (sezione 4) | P1.6c, P1.3, P1.10 |
| 7 | Il grafo in parallelo su 1–4 core live, con il percorso critico | **Raggiunto**: accelerazione 3,56 su quattro; percorso critico 45,59 µs contro 45,38 previsti; 3659 scambi in un'ora senza un campione fuori posto | P1.7g |
| 8 | Q-13 (patch al kernel) e Q-14 (driver audio proprio) decise con i dati | **Raggiunto**: nessuno dei due serve; ADR 0026 e 0027 | P1.8, P1.9 |
| 9 | Rapporto, ADR aggiornati, punti aperti per la Fase 2, etichetta `fase-1` | Questo documento; etichetta `fase-1` sul commit `c2c2771` | P1.11 |

**Correzione del 2 dicembre 2026.** La versione etichettata numerava i criteri da 2 a 6 in un altro modo (il 3 era «il margine», il 5 e il 6 le due metà della regola sulle chiamate di sistema): li avevo ricostruiti dal piano, perché il prompt non è nel repository. La numerazione qui sopra è quella del prompt, dalla nota dell'utente del 2 dicembre. I numeri misurati non cambiano; la tabella della guida di P1.10 conserva la numerazione vecchia.

Il sottoprodotto che non era nei criteri: **le due strade lunghe del progetto, il driver audio nostro e le patch al kernel, non servono**. Il kernel è quello a monte con una patch di una riga.

## 2. La configurazione misurata

| Che cosa | Valore |
| --- | --- |
| Immagine | `0.0.1.20261128200517`, variante `dev` |
| Kernel | Linux 6.18.64 `PREEMPT_RT`, costruito il 27 novembre 2026; una patch fuori albero ([ADR 0026](../../adr/0026-driver-audio-di-serie-con-iso-asap.md)) |
| Profilo | `285k`: core live 4–7, `system` 16–19, `io` 20–23 |
| Riga di comando aggiunta dal profilo | `skew_tick=1 tsc=reliable isolcpus=domain,managed_irq,4-7 nohz_full=2-7 rcu_nocbs=2-7 irqaffinity=20-23 dawos.profile=285k snd_usb_audio.iso_asap=1` |
| Firmware | 3402 del 18 settembre 2026; microcodice `0x122` |
| Avvio | Secure Boot, radice verificata (`dm-verity`), `pti` spento |
| Driver grafico | `xe`, caricato all'avvio ([ADR 0022](../../adr/0022-driver-grafico-all-avvio.md)) |
| Interfaccia audio | Scarlett 18i20 di quarta generazione, su USB 2.0, comandata da `fcp-server`; retroazione implicita |
| Driver audio | `snd-usb-audio` a monte, con l'interruttore `iso_asap` acceso |
| Forma del buffer | `192:3` a 96 kHz (tre periodi di 2 ms); lo stesso tempo alle altre frequenze (`96:3` a 48 kHz, `384:3` a 192 kHz) |
| Motore | `dawos-engine`, quattro thread live a priorità real-time, uno per core live; il thread della scheda sul core 4 |
| Prove del motore | 13, 79, 36 e 38 prove nei quattro crate; nessun avviso di `clippy` |

Le impronte complete (configurazione del kernel, riga di comando, script della campagna) sono in `meta.txt` nella cartella della campagna.

## 3. Come è stato misurato

**Il motore misura sé stesso.** A ogni ciclo ogni thread scrive un record in un anello senza attese: l'istante dovuto, il risveglio, la fine dell'ingresso, del calcolo e dell'uscita. Un thread non real-time li raccoglie. In 24 ore: 172 921 788 record letti, nessuno perso.

**Il kernel è guardato da dentro.** La traccia del kernel sui quattro core live è letta in binario durante il giro e messa nelle fasi del ciclo: ogni chiamata di sistema e ogni ingresso non richiesto ha una fase, un thread e un nome. In 24 ore: 1,12 miliardi di record, nessuna pagina persa.

**Il segnale è contato.** Su un'uscita il motore suona un conteggio; un cavo lo riporta a un ingresso. Ogni campione che torna è confrontato con quello atteso: dice la lunghezza del giro al campione, ogni slittamento, e ogni campione fuori posto.

**Il carico è quello della Fase 0**, più la rete: `tools/campaign.sh` carica i venti processori non live con calcolo, memoria, disco e raffiche, a fasi; il PC manda e riceve traffico su due connessioni fisse. Dalla Fase 1 la campagna fallisce se il traffico medio scende sotto una soglia (40 GiB l'ora per verso).

**Dal lato di chi manda.** `tools/live-callers.sh` registra, con la pila del kernel, chi chiede a un core live di eseguire una funzione: il motore vede l'ingresso, questo strumento dice da dove viene.

**Il bus USB è letto ogni ora** per due secondi (`usbmon`): quanto tempo l'uscita passa presso il controller. Un microframe saltato lascerebbe quel tempo più lungo di 125 µs.

**Le previsioni sono scritte prima.** Ogni sottopasso ha una tabella di previsioni con il numero e con quanto ci si crede; l'esito dice quali hanno retto. Quelle sbagliate sono nel capitolo 5 del [quaderno](../../quaderno/05-errori-e-stime.md).

## 4. Risultati della campagna

Un giro solo del motore di 86 460 secondi (60 di avviamento non giudicati), dal 30 novembre al 1° dicembre 2026; in più un'ora a 48 kHz e una a 192 kHz il 28 novembre. Quattro thread, ognuno occupato per il 60 % del periodo da filtraggio vero.

| | 24 ore a 96 kHz | Un'ora a 48 kHz | Un'ora a 192 kHz |
| --- | --- | --- | --- |
| Verdetto | `PASS` | `PASS` | `PASS` |
| Cicli giudicati, per thread | 43 200 447 | 1 800 027 | 1 800 031 |
| Xrun, scritture corte | 0, 0 | 0, 0 | 0, 0 |
| Campioni del conteggio al loro posto | 8 300 245 032 | 175 682 159 | 702 730 391 |
| Campioni fuori posto, slittamenti | 0, 0 | 0, 0 | 0, 0 |
| Giro del conteggio, inizio e fine | 728 campioni, 7,58 ms | 369 campioni, 7,69 ms | 1449 campioni, 7,55 ms |
| Risveglio: medio, 99,99 %, peggiore (thread della scheda) | 3,87 / 13,75 / 18,54 µs | 3,67 / 9,00 / 14,86 µs | 3,69 / 10,25 / 15,48 µs |
| Risveglio peggiore, tutti i thread | 18,68 µs | 14,89 µs | 15,53 µs |
| Cicli con risveglio sopra i 20 µs | 0 | 0 | 0 |
| Margine minimo | 781,53 µs | 788,06 µs | 783,84 µs |
| Chiamate di sistema nel calcolo | 0 | 0 | 0 |
| Chiamate di sistema nell'attesa, per ciclo | 1 (scheda), 2 (altri) | lo stesso | lo stesso |
| Ingressi non richiesti nel calcolo | 32 (sezione 8) | 0 | 0 |
| Uscita presso il controller USB | 1100–1110 µs, 25 letture | 1115–1120 µs, 5 letture | 1100 µs, 5 letture |
| Microframe saltati | 0 | 0 | 0 |
| SMI, interventi termici | 0, 0 | 0, 0 | 0, 0 |

**Il risveglio nelle 24 ore**, thread della scheda: sotto i 5 µs il 93,7 % dei cicli, tra 5 e 10 il 6,2 %, tra 10 e 20 lo 0,03 % (13 720 cicli), sopra i 20 nessuno. In tutti i risvegli il processore era libero quando il periodo è scaduto: il tempo è quello del kernel per rimettere il thread in esecuzione, e per il thread della scheda l'attesa di un lock del driver audio (in media 1,4 µs, al più 14,4).

**Il calcolo nelle 24 ore**, thread della scheda: tra 1204,79 e 1218,47 µs su un periodo di 2000, in media 1205,72. Il bilancio lascia 781 µs nel caso peggiore.

**La campagna**: `PASS`; potenza del processore 118,6 W in media e 160,1 al massimo; 86 °C al massimo; nessuna interruzione di periferica sui core live; il collegamento di rete della macchina mai caduto; 92,8 GiB l'ora ricevuti e 95,1 mandati.

**La prova d'urto della protezione** (K-04, `dawos-k04-test`, 29 novembre): cinque casi su cinque. Un nodo bloccato è notato dopo 6,01 ms, il core live è libero dopo 6,04, un thread di riserva lavora dopo 8,00.

**Che cosa hanno detto le 24 ore che un'ora non diceva**: nulla si accumula (giro, tempo sul bus, margine); ciò che è raro esiste ed è piccolo (sezione 8).

## 5. La latenza (criterio 1)

Il requisito R-01 chiede meno di 10 ms di andata e ritorno. La misura è il giro per il cavo analogico: dall'uscita di linea all'ingresso di linea, convertitori compresi.

| Frequenza | Giro per il cavo, il più lungo visto | Forma |
| --- | --- | --- |
| 44,1 kHz | 9,07–9,09 ms | `96:3` |
| 48 kHz | 8,35 ms | `96:3` |
| 96 kHz | 7,85 ms | `192:3` |
| 192 kHz | 7,80 ms | `384:3` |

Quarta generazione, con la patch dell'ADR 0026: 400 avvii dei flussi (100 per frequenza), ripetuti tre volte, tutti sotto i 10 ms _(verificato, P1.8f e P1.8g)_. Senza la patch la stessa interfaccia dava 10,2 ms a 48 kHz e 10,9 a 44,1: R-01 non rispettato.

**Tra un avvio dei flussi e l'altro** il giro non è lo stesso (A-59). Sulla quarta generazione con `iso_asap`, nelle misure del conteggio di questa campagna e di P1.8: a 48 kHz 368, 369, 374 o 375 campioni; a 96 kHz 728 o 729; a 192 kHz tra 1448 e 1473. Dentro un avvio è costante al campione: in 24 ore, 728 all'inizio e alla fine.

**Il criterio era stato superato una prima volta in P1.5 sulla seconda generazione** (5,5–7,8 ms per il cavo, senza patch), con una riserva: a 192 kHz tre avvii su cento avevano uno slittamento di avvio. Sulla quarta generazione, dopo il rimedio di P1.8g, nei 400 avvii non c'è stato.

I tre scostamenti dal criterio com'era scritto, decisi dall'utente durante la fase:

- **tre periodi, non due** (D-14): con due periodi corti il segnale slittava senza xrun;
- **la ripetibilità «entro un campione» vale dentro un avvio dei flussi**, non tra un avvio e l'altro (A-59): tra avvii il giro cambia di qualche campione (a 48 kHz: 368, 369, 374 o 375);
- **l'avvio dei flussi ha un suo regime** (P1.8f, P1.8g): un avvio in cui il primo periodo non entra nel buffer è rimesso al suo posto dal motore, e il caso spontaneo non si è più visto in 400 avvii.

## 6. Il grafo (criterio 7)

Un grafo di nodi nativi (ingressi, guadagni, somme, ritardi, filtri, uscite) descritto in un file di testo, compilato fuori dal tempo reale in un programma per ogni thread, ed eseguito nel ciclo.

| Parte del criterio | Misurato |
| --- | --- |
| Lo stesso grafo su 1, 2, 3 e 4 core live, a 96 kHz | Ciclo entro il 7,2 % dal previsto; accelerazione 3,56 su quattro; percorso critico 45,59 µs contro 45,38 previsti |
| A 48 e 192 kHz | Nessun ciclo tagliato; accelerazione 3,58 e 3,69 |
| Lo scambio di grafo durante l'audio | Un'ora sotto carico, 3659 scambi, 351 362 246 campioni al loro posto e nessuno fuori; nessun xrun |
| Un nodo che si blocca | Abbandonato, e un grafo senza di lui in uso 16 ms dopo |
| Il carico sintetico | Filtraggio vero su AVX2, calibrato contro `dawos-dspbench`: classi entro lo 0,5 % |

## 7. Le due domande lunghe (criterio 8)

**Serve un driver audio nostro (Q-14)? No.** I tre millisecondi che la quarta generazione aveva in più stanno nel driver del controller USB, sotto qualunque driver audio: un trasferimento in uscita che parte a coda vuota viene messo in programma con due millisecondi di anticipo. Una riga in `snd-usb-audio`, dietro un interruttore, chiede al controller di consegnarlo appena possibile. La riserva dell'interfaccia sul bus resta: sotto carico la consegna più tarda di 238 000 ha usato 45 µs dei circa 115 disponibili. Confermata dalle 24 ore: [ADR 0026](../../adr/0026-driver-audio-di-serie-con-iso-asap.md).

**Servono le patch al kernel sul rinvio degli interrupt (Q-13)? No.** Gli ingressi non richiesti sui core live avevano tre cause, tutte fuori dal kernel: lo strumento di misura (un filtro BPF a ogni connessione SSH), uno strumento della campagna (`io_uring`), il motore stesso (la libreria C che restituiva memoria). Tolte alla fonte, un'ora sotto carico senza un ingresso. Le 24 ore ne hanno mostrato un quarto, del kernel, sei volte al giorno e due microsecondi l'uno: non cambia la decisione. [ADR 0027](../../adr/0027-nessuna-serie-sul-rinvio-degli-interrupt.md).

## 8. Gli ingressi non richiesti nelle 24 ore

In 172,8 milioni di cicli, 32 ingressi nel calcolo: otto momenti, ognuno sui quattro core.

| Funzione | Chi la manda | Quante volte | Nel calcolo | Perché |
| --- | --- | --- | --- | --- |
| `__bpf_arch_ibpb` | `sshd-auth` | 7 a motore acceso | 5 | I comandi dati per riprendere il traffico dopo che la rete di casa è caduta, tra le 17:49 e le 18:10 UTC del 30 novembre. Poi, per 19 ore, nessuno |
| `do_flush_tlb_all` | Un lavoratore del kernel | 6, una ogni tre ore e mezza circa | 3 | Il kernel restituisce le zone della propria memoria virtuale liberate e tenute da parte (`__purge_vmap_area_lazy`). Punto aperto A-78 |

Il passo più lungo del calcolo con un ingresso dentro: 2,06 µs. A motore spento lo strumento vede anche l'avvio e la fine della traccia del motore; stanno fuori dai cicli giudicati.

## 9. Che cosa la fase ha trovato che non si aspettava

- **La seconda generazione della Scarlett slitta**: con due periodi il giro cresceva di colpo senza xrun (A-58). Da lì i tre periodi.
- **La quarta generazione ha tre millisecondi in più**, e sono del controller USB, non del driver audio né dell'interfaccia.
- **Il periodo della scheda arriva a scatti di un millisecondo** (A-68): il bilancio del calcolo si conta dall'inizio vero del ciclo, non dall'istante nominale.
- **I denormali costano settanta volte**: FTZ e DAZ sono accesi su ogni thread live.
- **Lo strumento di misura fa parte del carico**: una connessione SSH, un punto di tracciamento acceso, un anello `io_uring` che si chiude arrivano ai core live.
- **Il motore disturbava sé stesso**: la libreria C restituiva al sistema la cima del mucchio tre volte l'ora.
- **Ciò che succede sei volte al giorno, in un'ora non esiste**: la pulizia della memoria del kernel si è vista solo nelle 24 ore.

## 10. Limiti di questa misura

- **Una macchina, un'interfaccia, un esemplare di ognuna.** Nulla dice di un'altra scheda madre o di un'altra interfaccia; la seconda generazione della 18i20 resta sul percorso a monte con i suoi punti aperti.
- **88,2 e 176,4 kHz non sono mai state misurate**: né calibrate né tenute per dieci minuti. Il requisito R-02 le comprende; P1.5 le aveva rimandate alla campagna, e la campagna ha misurato 48, 96 e 192 kHz. Passa alla Fase 2 (criterio 10 del suo prompt).
- **Una campagna sola di 24 ore.** I primi due tentativi sono stati interrotti per la rete; la ripetibilità da un giorno all'altro non è misurata.
- **Il carico del motore è sintetico**: quattro thread al 60 %, costo costante. Una sessione vera ha un costo che cambia a ogni ciclo, plugin di terzi, lo streaming dal disco e il MIDI. Nessuno dei quattro c'è.
- **Il margine è misurato al 60 %.** Che cosa succede all'85 % è stato visto per minuti (P1.7b), non per ore.
- **Le cause di tre fatti non sono misurate**: che cosa riempie la riserva di memoria del kernel (A-78); perché i cicli «cominciati in ritardo» sono meno nelle 24 ore che nelle ore singole; che cosa fa l'interfaccia quando un microframe salta davvero (non è mai saltato).
- **La calibrazione della latenza è al campione dentro un avvio**, non tra avvii (A-59).
- **Nessuna interfaccia grafica gira durante le misure**: il driver grafico è caricato, lo schermo è fermo (A-23).
- **Durante le 24 ore la rete di casa è caduta**, e sette connessioni SSH sono state aperte a motore acceso. Sono contate e nominate, ma il giro non è «senza che nessuno tocchi la macchina».

## 11. Che cosa resta aperto per la Fase 2

L'elenco completo è in [02-punti-aperti.md](../../02-punti-aperti.md). Qui ciò che la Fase 2 eredita da questa.

| Sigla | Che cosa | Perché conta per la Fase 2 |
| --- | --- | --- |
| A-78 | La pulizia della memoria del kernel, sei volte al giorno sui core live. Nel registro dei rischi del documento di progetto è il rischio che l'utente indica come **K-16** (la pulizia della memoria virtuale del kernel manda una richiesta a tutti i core); nel registro del repository K-16 è un altro rischio (il driver grafico sul kernel real-time): le due numerazioni vanno allineate | Contarla in una sessione vera, senza la campagna; con più processi la riserva potrebbe riempirsi più spesso |
| A-79 | Il firmware della Scarlett (`scarlett4-firmware`) non è software libero: si può ridistribuire senza modifiche, per prodotti Focusrite ([ADR 0024](../../adr/0024-interfaccia-fcp-server-e-firmware.md)) | Non riguarda le misure. Va deciso prima della variante `prod` e di ogni distribuzione pubblica dell'immagine |
| — | 88,2 e 176,4 kHz mai misurate | Criterio 10 della Fase 2 |
| A-73 | Il compilatore del grafo sottostima il ciclo su più thread (fino al 7 %) | La sessione di riferimento deve metterlo in conto |
| A-74 | Chi aspetta un nodo di un thread bloccato taglia i suoi cicli per intero | Con i plugin, il buco va misurato |
| A-71 | Il carico di riferimento costa il 14 % più del nucleo in C, ed è calibrato a 96 kHz | Prima di usarlo per dimensionare |
| A-68 | Il periodo della scheda a scatti di un millisecondo; i cicli «cominciati in ritardo» | È il limite inferiore del margine con carichi alti |
| A-59, A-62, A-58, A-57 | L'avvio dei flussi e l'assestamento, sulla seconda generazione | Solo se la seconda generazione resta supportata: decisione da prendere |
| A-53 | La Scarlett condivide il controller USB con tastiera e schermo touch | Mai misurato usando gli altri dispositivi: con l'interfaccia della Fase 3 succederà |
| A-63, A-64, A-65 | Un timer che tarda sui core `system`; il tick e il lock sul core dell'interrupt della scheda | Non affrontati: il risveglio è rimasto sotto i 20 µs. Tornano se l'obiettivo si stringe |
| A-67 | `fcp-server` acceso durante l'audio, e la sua licenza | Prima di ogni distribuzione |
| A-77 | Il messaggio di `fakeroot` nella costruzione dell'immagine | Un controllo sui proprietari dei file, mai fatto |

Tre regole che la fase lascia a chi scriverà la DAW:

1. **Un anello `io_uring` si apre una volta e si tiene** finché la sessione dura (ADR 0027).
2. **Il motore non restituisce memoria** al sistema mentre gira: chiede ciò che gli serve prima.
3. **Ciò che fa riscrivere al kernel il proprio codice si fa prima che l'audio parta**: tracce, filtri, moduli.

Fuori dalla fase, da decidere con l'utente: proporre a monte la patch `iso_asap`.

## 12. Le domande da D-10 a D-21

Il prompt chiedeva di riproporle. Sette servivano alla fase e sono decise; le altre passano.

| Domanda | Stato |
| --- | --- |
| D-11 (regola sulle chiamate di sistema), D-14 (forma del buffer), D-17 (backend), D-18 (regole per Rust), D-26, D-27, D-28 | Decise il 21 e 22 novembre 2026 ([le domande](../../fasi/fase-1/01-domande-da-d10-a-d21.md)) |
| D-10 (passaggio tra motore e host) | Decisa il 25 novembre per il grafo: assegnazione statica ([ADR 0025](../../adr/0025-grafo-assegnazione-statica.md)). Il passaggio verso l'host dei plugin resta per la Fase 4 |
| D-16 (carico di R-04) | Chiusa prima della fase (ADR 0011) |
| **D-12** (codifica del journal), **D-13** (contenuto del journal), **D-15** (automazione, mappa del tempo, compensazione), **D-20** (tempo musicale), **D-21** (annullamento) | **Aperte: sono le prime decisioni della Fase 2** |
| D-19 (trasporto MCP) | Aperta, per la Fase 3 |

## 13. Gli scostamenti dal prompt della fase

Dove la fase ha fatto qualcosa di diverso da ciò che il prompt diceva, e la decisione che lo giustifica.

| | Il prompt diceva | Che cosa si è fatto | Decisione |
| --- | --- | --- | --- |
| 1 | Due periodi da un quanto di 128, 256 o 512 campioni | **Tre periodi da 2 ms**: 96, 192 e 384 campioni secondo la frequenza. Il requisito R-01 del master prompt nomina ancora i quanti vecchi | D-14, utente, 22 novembre 2026: con due periodi il segnale slittava |
| 2 | Ripetibilità entro un campione | Entro un campione **dentro un avvio dei flussi**, non tra avvii | A-59, utente, 22 novembre 2026 |
| 3 | Campagna a 256 campioni | Forma `192:3`, quella di tutte le misure della fase | Utente, 28 novembre 2026 |
| 4 | Q-14: una «configurazione» del driver di serie che rispetti R-01 e l'ADR 0021 | Il driver di serie **con una patch del kernel di una riga** (`iso_asap`), dietro un interruttore. Non è una configurazione: è una modifica al kernel, piccola e fuori albero | [ADR 0026](../../adr/0026-driver-audio-di-serie-con-iso-asap.md), utente, 26 novembre 2026 |
| 5 | Al più, nel kernel, la serie sul rinvio degli interrupt tra core | Quella serie non è entrata. È entrata un'altra patch, `iso_asap`, con la regola dell'ADR 0007 sulle patch fuori albero | [ADR 0027](../../adr/0027-nessuna-serie-sul-rinvio-degli-interrupt.md), [ADR 0007](../../adr/0007-versioni-buildroot-e-kernel.md) |
| 6 | La Scarlett su una porta con un controller USB dedicato | Quel controller non esiste: le linee USB 2.0 delle porte Thunderbolt arrivano al controller del chipset, lo stesso di tastiera e schermo touch | Punto aperto A-53, da P1.0; mai misurato con gli altri dispositivi in uso |
| 7 | Fissare la frequenza della parte comune del processore | Non fissata: la coda dei ritardi aveva un'altra causa, lo schermo senza driver grafico | [ADR 0022](../../adr/0022-driver-grafico-all-avvio.md), P1.0 |
| 8 | La Scarlett 18i20 con `fcp-server` | Sviluppo sulla seconda generazione, accettazione sulla quarta, arrivata il 24 novembre | D-28, utente, 21 novembre 2026 |

## 14. Dove sono i dati

Le cartelle delle misure hanno ancora il percorso della Fase 0: `docs/misure/fase-0/raw/`.

| Che cosa | Dove |
| --- | --- |
| Le 24 ore: il motore | `raw/hours-20261130T131958Z-p110b` |
| Le 24 ore: la campagna | `raw/campaign-20261130T131939Z-p110b` |
| Le 24 ore: chi chiama i core live | `raw/callers-20261130T131945Z-p110b` |
| Il primo tentativo, sette ore, non giudicato | `raw/hours-20261129T100338Z-p110b`, `raw/campaign-20261129T100312Z-p110b` |
| L'ora a 48 kHz e quella a 192 kHz | `raw/hours-20261128T201605Z-p110a-48`, `raw/hours-20261128T213200Z-p110a-192` |
| La prova d'urto | `raw/k04-20261129T021928Z-p110a` |
| La latenza, 400 avvii | `raw/latency-20261127T221501Z-p18g` e le altre `latency-` |
| Il bus USB | `raw/usb-` |
| L'accettazione del grafo | `raw/graph-20261125T201428Z-p17g`, `raw/hours-20261126T003735Z-p17g` |
| Letture dell'interfaccia e degli avvii | `docs/misure/fase-1/` |
| Le guide dei passi, con scelte, previsioni e risultati | `docs/fasi/fase-1/` |
| La storia raccontata, gli errori e le regole | `docs/quaderno/` |
