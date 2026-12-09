# Fase 2 — Sessione e progetto: piano dei passi

- **Stato**: proposta del 2 dicembre 2026; **le domande sono decise** lo stesso giorno (tutte le raccomandate) e l'utente ha dato il via al raccordo: [P2.0](P2.0-raccordo.md). È la «Parte 3» del documento 0 per la Fase 2.
- **Origine**: prompt della Fase 2 consegnato dall'utente il 2 dicembre 2026, nella versione aggiornata lo stesso giorno (i progetti stanno da subito nella home cifrata); schede «Strato 3 — Memoria e file system», «Livello comandi e agenti», «Strato 5 — Motore audio» e «Strato 4 — Audio e MIDI» del documento di progetto, che non sono nel repository; la Parte 2 del [documento 0](../../00-revisione-specifiche-fase0.md) (specifica delle interfacce trasversali, versione 0); il [rapporto della Fase 1](../../misure/fase-1/rapporto.md).
- **Documenti che lo accompagnano**: [le domande](01-domande-della-fase-2.md); [il progetto, in bozza](P2.1-progetto-sessione-journal-tempo.md).

## Obiettivo e prodotti

Alla fine della fase dawOS apre un progetto, lo suona dal disco, ci registra sopra e lo salva continuamente; ogni modifica passa da un comando con il suo autore; il progetto si recupera dopo un crash. Tutto da riga di comando.

La domanda della fase: **la sessione di riferimento di R-04, con il carico dei plugin simulato da nodi nativi, regge sul 285K dal disco vero, con la parte anticipativa e la registrazione?**

| Prodotto | Dove |
| --- | --- |
| Il modello del progetto e i comandi | `crates/dawos-model/` |
| Il journal e il formato del progetto | `crates/dawos-journal/` |
| La sessione | `crates/dawos-session/` |
| Il client da riga di comando | `crates/dawos-ctl/` |
| Lo streaming e la registrazione | Da decidere dove (domanda D-30) |
| Il motore, che diventa un servizio | `crates/dawos-engine/` e i suoi crate |
| Le misure | `docs/misure/fase-2/` |
| Il rapporto di fase, con l'elenco degli scostamenti dal prompt | `docs/misure/fase-2/rapporto.md` |

I nomi dei crate sono una proposta: li fissa il progetto (P2.1).

## Che cosa il prompt presuppone, e lo stato reale

| Il prompt dice | Stato al 2 dicembre 2026 | Che cosa propongo |
| --- | --- | --- |
| Il compilatore del piano «esce dalla riga di comando del motore ed entra» nella sessione | Il compilatore è il crate `dawos-graph`, già separato dal motore: lo usa `dawos-engine` dalla riga di comando _(verificato)_ | La sessione usa lo stesso crate. Il piano compilato oggi è una struttura in memoria del motore, non un blocco di byte indipendente dalla posizione come nella specifica 2.7: va deciso come attraversa il confine tra i processi (progetto, sezione 3) |
| I comandi arrivano al motore «in code senza lock» | Il motore ha già un anello senza attese (`dawos-rt::ring`) e uno scambio di grafo al confine di un ciclo (`swap`), tutti dentro un processo _(verificato)_ | Gli stessi meccanismi su memoria condivisa tra processi |
| Nodi nativi a schedulazione dinamica tra i worker (specifica 2.7) | **Superato**: l'[ADR 0025](../../adr/0025-grafo-assegnazione-statica.md) assegna ogni nodo a un core alla compilazione | La specifica 2.7 si aggiorna; il dominio anticipativo segue la stessa regola |
| `dawosd` crea le coppie di socket e avvia i processi (specifica 2.3) | `dawosd` non esiste; oggi il motore lo avvia `systemd-run` dagli strumenti di prova | Domanda D-29 |
| Il carico della campagna, come nelle fasi precedenti | La campagna carica i core 0–3 e 8–15, che sono il dominio dove andrà il calcolo anticipativo _(verificato in `meta.txt`: `load_cpus: 0-3,8-15,16-19`)_ | Domanda D-31: senza una decisione, il criterio 1 (75 % del dominio anticipativo) non è misurabile |
| Priorità di I/O per richiesta | Le priorità contano solo se lo scheduler di I/O del disco le legge; sui dischi NVMe il valore di serie è spesso «nessuno scheduler» _(da verificare sul 285K)_ | Una lettura nel raccordo (P2.0); rischio K-25 |
| I progetti stanno già nella home cifrata: un'immagine LUKS2 su dispositivo loop, con dm-crypt aperto senza code di lavoro (decisione dell'utente del 2 dicembre 2026) | È la configurazione dell'[ADR 0004](../../adr/0004-partizioni-dei-dati.md), misurata nella Fase 0 con `fio` (esperimento E-05): lo streaming reggeva con largo margine, e una `fdatasync` costava 5–6 ms su un file già scritto e 10–13 su uno che cresce. `systemd-homed` arriva in Fase 6: **oggi quell'immagine non esiste**, va creata a mano sulla partizione `homes` | Il raccordo (P2.0) crea un'immagine di prova con le stesse opzioni che userà `homed`, e la misura con il carico vero della sessione: 197 MB al secondo in lettura, sedici file in scrittura. Come si sblocca senza mettere chiavi nel repository è la domanda D-37. Rischio K-35 |
| Un file di registrazione oltre i 4 GiB in due ore | Una traccia mono a 96 kHz in virgola mobile a 32 bit arriva a 2,6 GiB in due ore; una stereo a 5,1 _(calcolo)_ | Una delle sedici tracce registrate è stereo |
| Endpoint UMP diretti per i dispositivi MIDI 2.0 | Nessun dispositivo MIDI 2.0 disponibile: le tastiere dell'utente e la Scarlett sono MIDI 1.0 | Il percorso UMP diretto si scrive e si prova con il dispositivo virtuale del kernel, non con un dispositivo vero: scostamento da dichiarare |
| K-16 è la pulizia della memoria virtuale del kernel | Nel registro del repository K-16 è «driver grafico sul kernel real-time» ([registro delle modifiche](../../01-registro-modifiche-v1.md)) | **Deciso il 6 dicembre 2026**: vale la numerazione del repository; la pulizia della memoria è il rischio K-36 |

## Ordine dei passi

Un passo non si considera chiuso finché il suo criterio non è stato eseguito e annotato. Ogni passo segue il protocollo: file completi, scelte spiegate, comandi esatti, versioni e API da verificare, previsioni scritte prima, attesa dei risultati. I passi grandi si dividono in sottopassi quando si aprono, come nella Fase 1.

| Passo | Contenuto | Criteri che prepara o chiude |
| --- | --- | --- |
| P2.0 | **Raccordo.** Nessun codice nuovo nel motore: letture e misure con gli strumenti che ci sono. A-53 con le tastiere MIDI collegate e in uso; A-78 a macchina ferma per qualche ora, senza campagna; A-66 riletto e chiuso o aggiornato; calibrazione e dieci minuti a 88,2 e 176,4 kHz; **la home cifrata di prova** (immagine LUKS2 su loop, sulla partizione `homes`) e la sua misura con il carico della sessione; lo scheduler di I/O e lo spazio del disco; il trasporto MIDI della Scarlett letto dai descrittori USB. **P2.0a misurato** il 5 dicembre 2026: letture fatte; 8,54 ms a 88,2 kHz e 8,22 a 176,4, dieci minuti senza xrun: **criterio 10 raggiunto** ([guida](P2.0-raccordo.md)). **P2.0b e P2.0c misurati** (5 e 6 dicembre): la home cifrata regge il carico del disco della sessione; la tastiera suonata non disturba; zero pulizie della memoria del kernel in quattro ore a macchina ferma. **Passo misurato per intero** | 10 |
| P2.1 | **Progetto**, senza codice: `dawos-session` e il protocollo con il motore, il journal e il formato del progetto, il modello del tempo, lo streaming. **Consegnato** il 6 dicembre 2026: [progetto](P2.1-progetto-sessione-journal-tempo.md) definitivo e ADR da 0028 a 0032; D-36 decisa lo stesso giorno | — |
| P2.2 | **Il modello, i comandi e il journal, senza audio.** Il progetto in memoria, le transazioni, il journal su disco, il recupero, l'annullamento; `dawos-ctl`. Si prova tutto sul PC di sviluppo; sul 285K solo i tempi del disco. **Chiuso** il 9 dicembre 2026 ([guida](P2.2-modello-comandi-journal.md)): criterio 5 raggiunto, con la corrente tolta due volte | 5; metà del 6 |
| P2.3 | **Il motore comandato dalla sessione.** Il motore come servizio; il piano compilato nella sessione e scambiato nel motore; parametri e automazione al confine del buffer; la sessione che muore e torna. **Aperto** il 9 dicembre 2026, in sei sottopassi ([guida](P2.3-il-motore-comandato.md)) | 6 |
| P2.4 | **Streaming e trasporto.** La riproduzione dal disco; posizionamento, ciclo; il conteggio di P1.5 letto da un file, per contare i campioni fuori posto | Prepara 1 |
| P2.5 | **Registrazione e crash.** Take in BWF e RF64, allineate al giro calibrato; pre-roll; le trenta prove di crash | 3 (prima volta), 4 |
| P2.6 | **MIDI.** UMP nel motore, sequencer ALSA per i dispositivi 1.0, registrazione e riproduzione al campione; il metronomo | 8 |
| P2.7 | **Anticipativo e promozione.** I thread del dominio anticipativo, i punti d'incontro, la promozione al tocco, la verifica del bilancio | 7 |
| P2.8 | **La sessione di riferimento e la campagna.** Prova generale di due ore, poi le 24 ore; la variante a 192 kHz; la registrazione di due ore durante la riproduzione | 1, 2, 3, 9 |
| P2.9 | **Chiusura.** Rapporto, ADR, aperti per la Fase 3 | 11 |

### Perché quest'ordine

È quello suggerito dal prompt, con due differenze.

- **Le frequenze mancanti vanno nel raccordo**, non in fondo: sono dieci minuti l'una con strumenti che esistono, e chiudono subito un criterio.
- **L'anticipativo viene dopo il MIDI e prima della campagna**, come nel prompt, ma lo considero il passo più rischioso della fase (K-26, K-30): se durante P2.3 vedo che il confine tra i due domini condiziona il formato del piano, ne anticipo il progetto di dettaglio, non il codice.

### Che cosa lascio fuori, e lo dico

- **Il congelamento delle tracce** (freeze): la variante a 192 kHz si misura senza, e il rapporto dice quanto manca. L'ADR 0011 lo ammetteva per quella variante; il prompt della Fase 2 chiede solo «quanto manca e dove».
- **La compensazione della latenza dei plugin**: Fase 4. In questa fase c'è solo l'allineamento delle take al giro calibrato e il ritardo dei nodi nativi.
- **Le chiavi, gli utenti, i permessi veri**: Fase 6. L'autore di un comando è l'utente di sistema che apre il socket; oggi è sempre `root`, ed è scritto.

## Rischi nuovi del registro K

Il registro del repository arriva a K-24. Aggiungo questi.

| Id | Rischio | Gravità | Quando si scopre |
| --- | --- | --- | --- |
| K-25 | Le priorità di I/O per richiesta non hanno effetto senza uno scheduler che le legga; con uno scheduler, il costo per richiesta sale. La cache anticipativa potrebbe rubare il disco alla riproduzione | Media | P2.0 (lettura), P2.4 (misura) |
| K-26 | Il dominio anticipativo divide i core 0–3 e 8–15 con tutto il resto della DAW e con il carico della campagna: il 75 % del criterio 1 dipende da che cos'altro gira lì | Alta | P2.7, P2.8 |
| K-27 | Più processi, più ingressi sui core live: ogni processo che nasce, muore, mappa o restituisce memoria può mandare richieste a tutti i core (A-75, A-78). La sessione, il client e lo streaming sono processi nuovi | Media | P2.2 in poi, con `live-callers` |
| K-28 | Journal e streaming sullo stesso disco: una sincronizzazione del journal ritarda una lettura della riproduzione, o il contrario. Nella Fase 0 una `fdatasync` costava 5 ms su un file già scritto e il doppio su uno che cresce | Media | P2.2 (tempi), P2.4 |
| K-29 | Registrare su spazio preallocato con scritture dirette: la prima scrittura di ogni blocco costa al file system un aggiornamento dei metadati. Sedici file insieme, per due ore | Media | P2.5 |
| K-30 | «Identico bit per bit» tra tutto live e live più anticipativo: basta un ordine diverso in una somma, o un processore che usa un'istruzione diversa (i core efficienti e quelli veloci), per perdere l'identità | Alta | P2.7 |
| K-31 | Il MIDI della Scarlett viaggia sullo stesso bus USB dell'audio, e le tastiere sullo stesso controller (A-53): errore e jitter di registrazione dipendono dal bus, non dal nostro codice. Il MIDI 1.0 su USB ha una risoluzione propria dell'ordine del millisecondo _(da verificare sui descrittori)_ | Media | P2.0, P2.6 |
| K-32 | L'ampiezza: questa fase ha dieci criteri e sei sottosistemi nuovi, contro i nove criteri e i due sottosistemi della Fase 1, che ha preso undici giorni fitti (K-05) | Alta | Continuo |
| K-33 | Dieci riavvii senza sincronizzazione sul 285K: il file system si recupera da sé, ma l'immagine conta i tentativi d'avvio e ha una partizione di stato. Un riavvio brusco ripetuto non deve far scattare il ritorno all'immagine precedente _(da verificare)_ | Bassa | P2.5 |
| K-35 | Tutto il disco della DAW passa da tre strati: il file system dentro l'immagine, dm-crypt, il dispositivo loop sopra un altro file system. La Fase 0 li ha misurati con `fio`, non con `io_uring`, buffer registrati e priorità per richiesta: le priorità potrebbero non attraversare gli strati, la cifratura lavora sui core `io` (senza code di lavoro, nel contesto di chi completa la richiesta), e preallocare dentro l'immagine non prealloca sotto | Alta | P2.0 (misura), P2.4, P2.5 |
| K-36 | Il kernel restituisce a blocchi la propria memoria virtuale liberata e chiede a tutti i core, i live compresi, di dimenticarne gli indirizzi (A-78): sei volte in 24 ore sotto la campagna, due microsecondi l'una. Con i processi nuovi della fase la riserva potrebbe riempirsi più spesso. Nel documento di progetto dell'utente questo rischio ha il numero K-16, che nel repository è il driver grafico: vale la numerazione del repository (decisione del 6 dicembre 2026) | Media | P2.8, con `live-callers` |
| K-34 | Il formato del journal nasce ora e dura anni: un errore di progetto qui costa una migrazione di ogni progetto esistente (K-12) | Alta | P2.1, P2.2 |

## Ciò che serve all'utente

### Il cavo MIDI

Un cavo MIDI a cinque poli, dall'uscita all'ingresso MIDI della Scarlett, per il criterio 8: **c'è già** (prompt aggiornato). Lo uso nel raccordo per leggere il trasporto.

### Le tastiere

I controller MIDI 1.0 USB che userai. Nel raccordo (P2.0) vanno collegati **alle porte che userai davvero** e suonati mentre il motore gira: è la misura di A-53.

### Lo spazio su disco

**Dentro la home cifrata**, cioè in un'immagine sulla partizione `homes` (circa 650 GiB secondo l'ADR 0004), in tutto circa **200 GiB** _(stima)_; propongo un'immagine di 250 GiB:

| Che cosa | Quanto |
| --- | --- |
| La sessione di riferimento: 256 tracce stereo a 96 kHz, in virgola mobile a 32 bit, cinque minuti in ciclo | 55 GiB |
| La stessa a 192 kHz, per la variante stress | 110 GiB (oppure si rigenera al posto della prima) |
| La registrazione di due ore: quindici tracce mono e una stereo a 96 kHz | 44 GiB |
| Le prove di crash, il journal, la cache | Meno di 10 GiB |

La durata del ciclo e il formato delle tracce sono nella domanda D-32. Il file di 64 GiB che la campagna usa per caricare il disco sta su `shared`, un'altra partizione dello stesso disco. Quanto spazio c'è davvero su `homes` lo legge il raccordo.

### Le decisioni

Le domande del [documento che accompagna questo piano](01-domande-della-fase-2.md): cinque riproposte e otto nuove. Tre fermano il progetto finché non sono decise: D-29 (chi avvia i processi), D-30 (dove sta il disco), D-31 (il carico della campagna). D-37 (come si sblocca la home di prova) ferma il raccordo.

## Le dipendenze nuove

Regola D-18: una per una, con versione e motivo; la versione fissata con il segno di uguale; i sorgenti in `crates/vendor`. Le versioni qui sotto sono quelle del registro al 2 dicembre 2026 _(verificato con `cargo search`)_; che compilino con Rust 1.88 e quali dipendenze portino con sé lo verifico prima di chiederti l'approvazione definitiva, in P2.2 e P2.4.

| Crate | Versione | Per che cosa | Alternativa | Che cosa propongo |
| --- | --- | --- | --- | --- |
| `minicbor` | 2.3.1 | Codifica e decodifica CBOR del journal e del socket (D-12) | `ciborium` 0.2.2, che porta `serde` e le sue macro; oppure un codificatore scritto a mano | **`minicbor`, senza le sue macro**: la codifica di ogni tipo si scrive a mano, esplicita, ed è ciò che si vuole per un formato che dura anni. Da verificare: che senza macro non porti altre dipendenze |
| `io-uring` | 0.7.17 | L'accesso a `io_uring`: anelli, buffer registrati, file fissi, priorità per richiesta | `rustix` 1.1.6, più grande; oppure le chiamate a mano in `dawos-rt::sys` | **`io-uring`**: è l'involucro sottile delle tre chiamate, e usa `libc`, `bitflags` e `cfg-if` che abbiamo già. Scriverlo a mano vorrebbe dire ricopiare le strutture del kernel |

Che cosa **non** propongo di far entrare, e perché:

| Bisogno | Scelta |
| --- | --- |
| CRC32C dei record | A mano, con l'istruzione del processore (SSE 4.2), in `dawos-rt::sys`: venti righe. **Cambiato in P2.2a**: a mano ma a tabella, senza `unsafe`, in `dawos-codec` ([perché](dipendenze.md)) |
| UUID versione 7 | A mano: 48 bit di tempo e 74 di caso dal kernel. **Cambiato in P2.2a**: 12 dei 74 bit sono un contatore, perché gli identificativi dello stesso millisecondo restino in ordine |
| JSON del manifest e di `dawos-ctl` | A mano, come già `topology.json`: uno scrittore e un lettore minimi. Evita `serde` |
| La concatenazione BLAKE3 dei record del journal (specifica 2.6) | **Domanda D-34**: rimandarla o far entrare `blake3` 1.8.9 |
| La compressione dei punti di ripristino (`zstd`) | Rimandata: i punti di ripristino si scrivono non compressi. `zstd` è una libreria C con il suo involucro |
| BWF, RF64, MIDI Clip File | A mano: sono intestazioni |
| Un esecutore asincrono (`tokio` e simili) | No: la sessione è un ciclo solo, su un thread, con `poll` |

## Che cosa ho verificato e che cosa no

- _(verificato)_ Lo stato del repository descritto nella tabella «che cosa il prompt presuppone»; le versioni dei crate nel registro; i domini dei core nel profilo `285k`.
- _(stima)_ Lo spazio su disco e le dimensioni dei file.
- _(da verificare)_ Tutto ciò che riguarda la macchina e che il raccordo legge: scheduler di I/O, spazio libero, trasporto MIDI della Scarlett, comportamento del conteggio dei tentativi d'avvio.
- **Non ho letto** le schede del documento di progetto che il prompt nomina (Strato 3, Strato 4, Strato 5, Livello comandi): non sono nel repository. Ho lavorato sul prompt, sulla Parte 2 del documento 0 e sugli ADR. Dove il progetto in bozza si allontana da quelle schede non posso saperlo: se me le passi, lo confronto.
