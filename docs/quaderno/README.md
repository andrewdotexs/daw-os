# Il quaderno di dawOS

Questo quaderno spiega **che cosa stiamo costruendo, come lo proviamo e dove abbiamo sbagliato**. È scritto per essere letto da capo, da chi sa programmare ma non ha mai messo le mani su un sistema audio in tempo reale.

Non sostituisce le guide dei passi (`docs/fasi/`), che dicono che cosa fare e che cosa è stato misurato, né le decisioni (`docs/adr/`). Le racconta: mette in fila i concetti, dice che cosa vogliono dire i numeri che le prove stampano, e tiene il conto degli errori.

## Come è fatto

| Capitolo | Che cosa c'è | Quando serve |
| --- | --- | --- |
| [1. Il quadro](01-il-quadro.md) | Che cos'è dawOS, perché è fatto così, i numeri che contano | Per cominciare |
| [2. I concetti](02-i-concetti.md) | L'audio digitale, il tempo reale, la scheda, il motore, il grafo, il calcolo: dal basso verso l'alto | Quando un termine non è chiaro |
| [3. Le prove e come leggerle](03-le-prove.md) | Ogni strumento di misura, ogni colonna e ogni riga delle sue uscite | Davanti a un'uscita da interpretare |
| [4. La storia, passo per passo](04-la-storia.md) | Che cosa si è fatto in ogni passo, che cosa si è imparato | Per sapere come ci siamo arrivati |
| [5. Errori e stime sbagliate](05-errori-e-stime.md) | Ciò che avevamo previsto e non era vero, e perché | Per non rifarli |
| [6. Glossario](06-glossario.md) | I termini e le sigle, in ordine alfabetico | Per cercare una parola |

L'ordine consigliato è questo: il quadro, poi i concetti, poi la storia. Il capitolo sulle prove e il glossario si consultano.

## Figure e PDF

Le figure stanno in `img/`, in formato SVG, e sono disegnate da uno script, `tools/quaderno-figures.py`, a partire dai numeri scritti nello script stesso: quando un passo cambia un numero, si cambia lì e si ridisegna.

```bash
tools/quaderno-figures.py
```

Il quaderno c'è anche in PDF: `pdf/quaderno-dawos.pdf`, con tutti i capitoli, rigenerato a ogni aggiornamento del quaderno. Si rifà con:

```bash
tools/quaderno-pdf.sh
```

Un PDF per ogni capitolo si ottiene con `tools/quaderno-pdf.sh --chapters`, in `pdf/capitoli/`: quelli non stanno nel repository (decisione del 26 novembre 2026: facevano crescere la storia di git di circa 4 MB a ogni passo). Lo script usa `pandoc` e un Chromium.

## Le convenzioni

- **Un numero è sempre detto con la sua provenienza**: _(verificato)_ se è stato misurato o letto, _(stima)_ se è un conto fatto prima della misura, _(ipotesi)_ se è una spiegazione che i numeri non contraddicono ma non dimostrano.
- **Le sigle** come R-01, K-04, A-68, D-10 sono spiegate nel [glossario](06-glossario.md#le-sigle-del-progetto).
- **Nessun dato privato**: indirizzi, numeri di serie e nomi delle macchine non stanno nel repository. Nei comandi si scrive `INDIRIZZO`.
- I termini inglesi restano in inglese quando sono quelli che si trovano nei manuali e nei messaggi del kernel (_xrun_, _period_, _watchdog_): la prima volta sono spiegati, poi usati.

## Come si aggiorna

Il quaderno si aggiorna **alla chiusura di ogni passo**, insieme alla guida del passo:

1. nel capitolo 4, la voce del passo: che cosa si è fatto, che cosa è venuto fuori;
2. nel capitolo 5, ogni previsione che la misura ha smentito, con ciò che si era previsto, ciò che è stato misurato e il perché, se si sa;
3. nel capitolo 2 i concetti nuovi, nel capitolo 3 gli strumenti nuovi e le colonne nuove, nel glossario i termini nuovi.

Un passo senza errori e senza concetti nuovi ha comunque la sua voce nel capitolo 4.

**Aggiornato a**: passo P1.7g chiuso, e con lui tutto P1.7 (criterio 7 raggiunto); P1.8a, P1.8b e P1.8c misurati: i tre millisecondi sono del controller USB, e una patch di una riga ne toglie due a macchina ferma; P1.8d misurato: la patch regge un'ora sotto carico e cento avvii per frequenza, e la quarta generazione sta sotto i 10 ms a tutte le frequenze; la patch è adottata e il driver nostro non si scrive (ADR 0026); P1.8e misurato: sotto carico la consegna più tarda ha consumato 45 µs dei circa 115 disponibili, nessun microframe saltato; P1.8f misurato: quattrocento avvii senza scritture corte, e l'avvio «corto di un millisecondo» ha una spiegazione e un rimedio (P1.8g). **Passo P1.8 chiuso**: il driver audio è quello di serie con una patch di una riga, e la quarta generazione sta sotto i 10 ms a tutte le frequenze. P1.9a misurato: i tre tipi di interruzione dei core live hanno ognuno un responsabile, e nessuno è il kernel per conto suo; la serie di patch al kernel non si adotta (ADR 0027). P1.9b misurato: un'ora sotto carico senza un'interruzione sui core live. **Passo P1.9 chiuso**: criterio 8 raggiunto per intero (28 novembre 2026). P1.10a misurato: un'ora a 48 kHz e una a 192 kHz sotto carico, tutte e due senza un xrun e senza un'interruzione; prova d'urto cinque su cinque. P1.10b misurato: 24 ore a 96 kHz senza un xrun, risveglio peggiore 18,7 µs, e un tipo nuovo di interruzione, del kernel, sei volte al giorno. **Passo P1.10 misurato per intero: criteri 2–6 raggiunti** (1° dicembre 2026). **Fase 1 chiusa** (etichetta `fase-1`, 2 dicembre 2026): il rapporto è in `docs/misure/fase-1/rapporto.md`. Rapporto rivisto il 2 dicembre sulla nota dell'utente. **Fase 2 aperta**: piano, domande e progetto in bozza; le domande decise il 2 dicembre; P2.0a misurato il 5 dicembre: criterio 10 raggiunto (88,2 e 176,4 kHz), e un avvio corto a 176,4 kHz (A-80), con un'ipotesi sulla causa smentita lo stesso giorno. P2.0b, primo giro misurato: la home cifrata regge il carico del disco della sessione; con un lettore ingordo le scritture si fermano fino a un secondo, e uno scheduler le protegge. Secondo giro misurato: nessuna configurazione dello scheduler è pulita. Terzo giro misurato: conta la quantità letta, e la limita il nostro processo (D-38, da decidere). **Passo P2.0 misurato per intero** (6 dicembre 2026): la tastiera suonata non disturba l'audio; quattro ore a macchina ferma senza un'interruzione. P2.1 consegnato: il progetto definitivo e gli ADR da 0028 a 0032. P2.2a consegnato: i mattoni della sessione (identificativi, CRC, impronta, JSON, CBOR) e le prime due dipendenze della fase. P2.2a provato il 7 dicembre: quattro previsioni su quattro. **P2.2a chiuso.** P2.2b consegnato: il progetto in memoria, la conversione tra tick e campioni (con l'inversa ridefinita), il formato in byte e il suo registro. P2.2b provato l'8 dicembre: quattro previsioni su quattro. **P2.2b chiuso.** P2.2c consegnato: il journal su disco (segmenti, record, recupero, punti di ripristino, manifest), con tre scelte di formato da confermare. P2.2c provato l'8 dicembre: sette previsioni su otto, le tre scelte confermate. **P2.2c chiuso.** P2.2d consegnato il 9 dicembre: i 45 comandi che cambiano il modello, le modifiche trovate per confronto, le transazioni, l'annullamento che sopravvive alla chiusura; sei scelte da confermare. P2.2d provato il 9 dicembre: sei previsioni su sei, le sei scelte confermate. **P2.2d chiuso.** P2.2e consegnato il 9 dicembre: `dawos-session` e `dawos-ctl`, il socket a pacchetti e il suo protocollo, l'autore detto dal kernel, la fine brusca e la riapertura; quattro previsioni su otto, un tetto alla cronologia; otto scelte da confermare. P2.2e provato il 9 dicembre: cinque previsioni su cinque di quelle misurate, quattro sui tempi non misurate; le otto scelte confermate. **P2.2e chiuso.** P2.2f consegnato il 9 dicembre: i due programmi nell'immagine, il gruppo `dawos`, la misura del disco nella home cifrata e la macchina fermata di colpo, da provare sul 285K; cinque scelte da confermare. P2.2f misurato il 9 dicembre: dodici previsioni su diciotto; la corrente tolta due volte senza perdere nulla di ciò che era stato dichiarato sicuro (**criterio 5 raggiunto**); un punto di ripristino ferma la sessione per 113–131 ms. **P2.2f chiuso, e con lui P2.2.** **P2.3 aperto**, in sei sottopassi proposti. P2.3a consegnato il 9 dicembre: il punto di ripristino lo fa un altro thread, e il comando più lento passa da 20 ms a meno di uno sulla macchina di sviluppo; da provare sul 285K.
