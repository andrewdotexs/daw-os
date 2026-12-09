# ADR 0028 — I processi della DAW: sessione, motore, disco

- **Stato**: accettata dall'utente (domande D-29, D-30 e D-38, decise il 2 e il 6 dicembre 2026; D-36 decisa il 6 dicembre 2026).
- **Data**: 6 dicembre 2026
- **Origine**: prompt della Fase 2; specifica 2.3 del [documento 0](../00-revisione-specifiche-fase0.md); [ADR 0021](0021-core-live-senza-kernel.md) e [ADR 0027](0027-nessuna-serie-sul-rinvio-degli-interrupt.md); misure del [raccordo P2.0](../fasi/fase-2/P2.0-raccordo.md).

## Contesto

La Fase 2 aggiunge al motore tutto ciò che non è real-time: il progetto, i comandi, il journal, il disco. La specifica del 13 novembre prevedeva un supervisore nostro (`dawosd`) e non diceva in quale processo stanno i thread che leggono e scrivono i file.

La Fase 1 ha misurato che cosa arriva ai core live da fuori:

- **un processo che restituisce o rimappa memoria fa svuotare la TLB a tutti i core su cui girano i suoi thread** (A-75): chi condivide lo spazio di indirizzi con i thread live deve vivere con le loro regole;
- **il primo anello `io_uring` della macchina e l'ultimo** fanno riscrivere al kernel il proprio codice su tutti i core (ADR 0027).

Il raccordo della Fase 2 ha misurato il disco nella home cifrata (ADR 0004) con il carico della sessione di riferimento:

- 197 MB al secondo letti da 256 file con la lettura più lenta a 15 ms, i core `io` sotto il 2 %, nulla sui core live oltre al primo e all'ultimo anello;
- **un lettore che prende dal disco tutto ciò che il disco dà (3,4 GiB al secondo) ferma le scritture fino a un secondo**; lo scheduler `mq-deadline` con le classi di priorità le protegge, ma ogni tanto lascia una `fdatasync` in attesa per secondi (1,9 e 6,5 s); lo stesso lettore tenuto a 400 MB al secondo, senza scheduler, non disturba.

## Decisione

1. **Tre processi di lunga vita**, più un client:

   | Processo | Che cosa fa | Dove gira |
   | --- | --- | --- |
   | `dawos-engine` | Il ciclo live, il calcolo anticipativo, la scheda | Core live; dominio anticipativo |
   | `dawos-disk` | Legge i file verso i buffer delle tracce, scrive le take | Dominio `io` |
   | `dawos-session` | Il modello, i comandi, il journal, il compilatore del piano | Dominio `system` |
   | `dawos-ctl` | Manda un comando e stampa la risposta | Dominio `system` |

2. **Li avvia e li tiene in vita `systemd`**, ognuno come servizio. `dawosd` non si scrive in questa fase. Il motore e `dawos-disk` ascoltano su un socket in `/run/dawos/`, da un thread non real-time; chi si collega riceve la memoria condivisa come descrittori.
3. **I thread live condividono lo spazio di indirizzi solo con codice che, dopo l'avvio, non restituisce memoria, non mappa e non apre nulla.** Il disco sta per questo in un processo suo.
4. **La memoria condivisa la crea il motore all'avvio**, una volta, per il massimo di tracce che gli si dice di reggere; nessuna mappatura nasce o muore mentre l'audio gira. Una sessione che si ricollega riceve gli stessi descrittori.
5. **`dawos-disk` tiene un anello `io_uring` aperto dall'avvio alla fine.**
6. **`dawos-disk` non è mai ingordo**: le letture non urgenti (la cache anticipativa) stanno sotto un tetto di quantità, per cominciare 400 MB al secondo. **Nessuno scheduler di I/O del kernel.** Le classi di priorità per richiesta si impostano comunque: non costano.
7. **Se la sessione muore**, motore e disco continuano con l'ultimo piano; se muore il motore, `dawos-disk` scrive ciò che resta nei buffer di registrazione e chiude i file.
8. **Il piano attraversa il confine già compilato, come dati** (D-36): la sessione compila con `dawos-graph` e manda la struttura compilata, che contiene solo numeri e indici; il motore la convalida e ne costruisce la forma che esegue, in un thread non real-time.
9. **La scheda audio si nomina per identità** (costruttore e prodotto USB), mai per numero o per posizione.

## Precisazioni del 9 dicembre 2026 (P2.2e)

**Confermate dall'utente il 9 dicembre 2026.** Il protocollo è in [protocollo-della-sessione.md](../fasi/fase-2/protocollo-della-sessione.md).

1. **La sessione serve tutti i client con un thread solo**, un pacchetto alla volta: l'ordine dei comandi è uno, ed è quello del journal. Non aspetta nessun client: chi non legge le risposte viene chiuso.
2. **Una risposta più lunga di una trama viaggia in più trame**, segnate con un flag nuovo (bit 2). La specifica prevedeva per i corpi grandi un descrittore allegato: resta possibile, e non serve per i 160 KiB di un progetto.
3. **`dawos-session` e `dawos-ctl` sono due programmi dello stesso crate** (`crates/dawos-session`): hanno in comune il protocollo, e le prove li lanciano insieme.

## Precisazioni del 9 dicembre 2026 (P2.2f)

**Confermate dall'utente il 9 dicembre 2026.**

1. **Il socket della sessione è del gruppo `dawos`**, con permessi `0660`: parla alla sessione chi è nel gruppo. L'immagine ha il gruppo; i client futuri (interfaccia, agente) avranno utenti propri che ne fanno parte.
2. **L'unità di systemd della sessione si scrive in P2.3**, insieme a quella del motore. In P2.2f la sessione si avvia con un'unità transitoria: quale progetto aprire non lo decide ancora nessuno.
3. **`dawos-session` e `dawos-ctl` arrivano nell'immagine dal pacchetto `dawos-engine`**, con i due programmi di misura del disco.

## Alternative scartate

- **Scrivere `dawosd` ora**: è il progetto, ma oggi il suo lavoro lo fa `systemd`, e la fase è già larga. Torna con l'host dei plugin (Fase 4).
- **Il disco nel processo del motore**: un processo in meno, ma `io_uring` e ogni mappatura che cambia arriverebbero ai core live.
- **Il disco nella sessione**: uccidere la sessione fermerebbe riproduzione e registrazione.
- **Le priorità di I/O con `mq-deadline`**, come il prompt della fase descrive: misurato, lascia sincronizzazioni in attesa per secondi.
- **Il piano come blocco di byte senza puntatori eseguito così com'è** (specifica 2.7): chiede di riscrivere l'esecutore del grafo, che è il cuore misurato della Fase 1. Resta la destinazione, se la costruzione nel motore si rivelasse un costo.
- **La descrizione del grafo compilata nel motore**: terrebbe nel motore le decisioni (quale nodo su quale core) che il prompt vuole nella sessione.

## Conseguenze

- **Due scostamenti dal prompt della fase**, da dichiarare nel rapporto: nessun supervisore nostro; la separazione tra riproduzione e cache la fa `dawos-disk`, non le priorità del kernel.
- **Un processo real-time apre un socket per nome** (la specifica 2.3 lo vietava): lo fa un thread fuori dai core live, prima che l'audio parta.
- **I buffer delle tracce sono memoria condivisa tra processi**: gli anelli della Fase 1 vanno portati lì, e il motore non si fida degli indici che l'altro lato scrive.
- **Il tetto è un numero nostro**, da misurare su ogni disco: dove sta la soglia tra 400 MB e 3,2 GiB al secondo non si sa (P2.4).
- **Il motore deve convalidare ciò che riceve**: indici nei limiti, ordine senza cicli, core esistenti.

## Quando si riapre

- Se `systemd` non basta a riavviare e ricollegare i processi nei tempi che servono (criterio 4 della fase).
- Se costruire nel motore la forma eseguibile del piano costa più di qualche decina di millisecondi per la sessione di riferimento, o porta ingressi sui core live.
- Se in P2.4 il tetto non basta a proteggere le scritture con `dawos-disk` vero.
- Con l'host dei plugin (Fase 4): processi non fidati, e allora `dawosd`.
