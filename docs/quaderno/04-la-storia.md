# 4. La storia, passo per passo

Ogni passo ha una voce: che cosa si è fatto, che cosa è venuto fuori, che cosa si è imparato. I numeri sono quelli delle guide dei passi (`docs/fasi/`), dove stanno anche i comandi e i file delle misure; qui sono tutti _(verificati)_ salvo dove è scritto altro. Gli errori sono accennati qui e raccolti nel [capitolo 5](05-errori-e-stime.md).

Le sigle dei passi: `P0.n` è la Fase 0, `P1.n` la Fase 1; una lettera in fondo (`P1.7c`) è un sottopasso, chiuso e misurato per conto suo.

## I passi in una tabella

| Passo | Quando | Dove | In una riga |
| --- | --- | --- | --- |
| P0.1 | 13 novembre | PC | L'ambiente per costruire l'immagine |
| P0.2 | 13 novembre | PC | La prima immagine che parte; il rapporto d'avvio |
| P0.3 | 13 novembre | PC | Il kernel real-time e gli strumenti di misura |
| P0.4a | 13 novembre | 285K | L'installazione sulla macchina vera |
| P0.4b | 15 novembre | 285K | Nessun rumore dal firmware; il limite di potenza a 160 W |
| P0.5a–f | 15 novembre | PC e 285K | Radice verificata, avvio firmato, due slot, aggiornamenti |
| P0.6a | 16 novembre | 285K | I profili di avvio; il fair server trovato e spento |
| P0.6b | 16 novembre | 285K | Riposo in C1, frequenza fissa, il prezzo del fair server spento |
| P0.6c | 17 novembre | 285K | I gruppi di controllo, il driver grafico |
| P0.6d | 17 novembre | 285K | Quanto vale un E-core; il disco cifrato |
| P0.6e | 18 novembre | 285K | La configurazione ferma |
| P0.7 | 19 novembre | 285K | 24 ore sotto carico: massimo 20,70 µs |
| P0.8 | 19 novembre | — | La chiusura della Fase 0 |
| P1.0 | 21 novembre | 285K | La coda spiegata: la grafica senza driver. Massimo 6,71 µs |
| P1.1 | 21 novembre | carta | Il progetto del ciclo e della protezione |
| P1.2 | 22 novembre | PC e 285K | Lo scheletro del motore |
| P1.3 | 22 novembre | 285K | Il ciclo e il cane da guardia: blocco visto in 8 ms |
| P1.4 | 22 novembre | 285K | La scheda; tre periodi; il riscaldamento |
| P1.5 | 23 novembre | 285K | La latenza: 5,5–7,8 ms sulla seconda generazione |
| P1.6a–e | 23–24 novembre | 285K | Il registro dei cicli; nessuna chiamata di sistema nel calcolo; due ore senza xrun |
| P1.12a–c | 24–25 novembre | 285K | La quarta generazione: 8,6–10,9 ms |
| P1.7a | 25 novembre | PC | Il grafo sulla carta |
| P1.7b | 25 novembre | 285K | Il bilancio dall'inizio vero del ciclo |
| P1.7c | 25 novembre | 285K | Il grafo nel ciclo: entro mezzo microsecondo dal previsto |
| P1.7d | 25 novembre | 285K | Il carico vero, calibrato |
| P1.7e | 25 novembre | 285K | Lo scambio del grafo: 179 scambi, nessun campione perso |
| P1.7f | 25 novembre | 285K | Il nodo che non ritorna: fuori dal grafo in 16 ms, nessun campione perso altrove |

## La Fase 0: la piattaforma

Dal 13 al 19 novembre 2026. La domanda della fase: **si può avere, su questa macchina, un insieme di processori su cui un thread riparte sempre entro 50 microsecondi?** La risposta è stata sì, con un massimo misurato di 20,70 µs in 24 ore sotto carico, sceso a 6,71 µs dopo una scoperta fatta all'inizio della Fase 1.

### P0.1: l'ambiente di sviluppo

_13 novembre, PC di sviluppo._ Si prepara il PC (Windows con WSL2 e Ubuntu) per costruire l'immagine con Buildroot e avviarla in una macchina virtuale. Lo strumento è `make check-env`, che controlla una cosa per riga e chiude con `RESULT: PASS`.

Che cosa si è imparato: la macchina virtuale ha bisogno di **KVM** (la virtualizzazione fatta dal processore vero), altrimenti il processore è emulato ed è decine di volte più lento. E due numeri che `check-env` leggeva non erano ciò che sembravano: i 954 GiB «liberi» erano la dimensione massima del disco virtuale di WSL, non lo spazio vero; i 7 GiB di memoria erano la metà che WSL prende se non gli si dice altro.

### P0.2: la prima immagine

_13 novembre, PC di sviluppo._ La prima immagine che parte: un caricatore (`systemd-boot`), il kernel, una radice a sola lettura compressa (EROFS), systemd. Nasce il **rapporto d'avvio**, la riga `DAWOS-BOOT-REPORT` che `make qemu-test` aspetta e giudica.

Il sistema è a regime 2,64 secondi dopo l'avvio del kernel con KVM, 13 in emulazione. Provando si trovano due difetti che nessuno aveva chiesto di cercare: un servizio di rete che apriva due porte verso l'esterno, e un gruppo di sistema mancante.

### P0.3: il kernel real-time

_13 novembre, PC di sviluppo._ Il kernel viene compilato con **PREEMPT_RT**, e nell'immagine entrano gli strumenti di misura: `rtla` e `cyclictest`. In macchina virtuale i massimi sono 619 e 489 µs: non sono misure, servono solo a vedere che gli strumenti funzionano.

Il criterio scritto nel progetto («il file `/sys/kernel/realtime` contiene 1») era sbagliato: in questo kernel quel file non esiste. Lo ha mostrato la prova, fallendo. È il primo caso di una regola che tornerà: **un criterio non provato è un'ipotesi**.

### P0.4a: l'installazione sul 285K

_13 novembre, 285K._ Una seconda immagine, da chiavetta, con un installatore che cancella il disco e scrive dawOS. Accesso remoto con SSH a sole chiavi.

È il passo in cui si vede la differenza tra macchina virtuale e hardware: sono servite tre correzioni **che in QEMU non potevano emergere**. Il firmware rifiutava il caricatore non firmato e avviava Windows; lo schermo restava muto perché la console non era tenuta accesa; e il kernel andava in panico all'avvio («Cannot disable locked x2apic») perché gli mancava un'opzione che su hardware vero è obbligatoria.

### P0.4b: il rumore di fondo e il caldo

_15 novembre, 285K._ Si misura ciò che nessuna configurazione di Linux può togliere: il tempo che firmware e hardware rubano ai processori. Lo strumento è `dawos-hwnoise`. Risultato: **nessun buco di un microsecondo o più, nessun SMI**, anche in quattro ore.

La sorpresa è stata termica: nella prima misura il processore è arrivato a **101 °C**. Il radiatore aveva una ventola sola su due (e, si è scoperto dopo, una collegata al connettore sbagliato). Tolta la scheda grafica dedicata, montata la seconda ventola e messo un **limite di potenza a 160 W**, la macchina sta a 83 °C. La curva misurata: circa 35 °C più 0,30 °C per watt.

Che cosa si è imparato: due serie di misure sono andate perse per un riavvio fatto prima di copiarle. Da allora i file si portano sul PC con `make measure-fetch` prima di toccare la macchina.

### P0.5a–f: un sistema che non si rompe

_15 novembre, PC e 285K._ Sei sottopassi che non riguardano l'audio ma ciò che gli sta sotto: un sistema che non può essere modificato per sbaglio e che torna indietro da solo se un aggiornamento va male.

| Sottopasso | Che cosa aggiunge | Come si prova |
| --- | --- | --- |
| P0.5a | Una partizione per lo stato che deve sopravvivere ai riavvii | Il campo `var=state` del rapporto |
| P0.5b | La radice verificata blocco per blocco (dm-verity) | `make qemu-tamper-test`: un byte cambiato, il sistema non parte |
| P0.5c | Kernel e riga di comando in un file firmato (UKI), Secure Boot | Lo stesso, cambiando un byte nel file di avvio |
| P0.5d | Due slot e il conteggio dei tentativi di avvio | `make qemu-ab-test`: tre avvii falliti, si torna alla versione di prima |
| P0.5e | Aggiornamenti firmati, mandati dal PC | `make qemu-update-test`, poi `make remote-update` |
| P0.5f | L'installazione definitiva sul 285K | Tutte le prove sopra, sull'hardware |

Sul 285K il ritorno alla versione precedente dopo tre avvii falliti prende 96 secondi.

Due cose da ricordare. P0.5e è passato **alla terza consegna**: Buildroot non ricostruisce un pacchetto quando gliene si cambiano le opzioni, e l'immagine non conteneva il programma degli aggiornamenti. E in P0.5f tre difetti veri sono stati trovati **leggendo il registro della costruzione**, non dalle prove: tra questi un timer che avrebbe riavviato la macchina ogni giorno alle 4:10. Da lì il campo `timers=none` del rapporto d'avvio.

### P0.6a: i profili e la prima misura sui processori live

_16 novembre, 285K._ Nascono i **profili di avvio** (quali processori a quale dominio) e `dawos-tune`, che all'avvio applica ciò che non si può scrivere nella riga di comando del kernel. Lo strumento nuovo è `dawos-osnoise`.

Senza isolamento un thread sui futuri processori live viene interrotto per 254–438 µs; con il profilo, 7 µs; alla chiusura del passo, **zero**. In mezzo c'è stata una caccia: un'interruzione al secondo su ogni processore live, che veniva dal **fair server** del kernel. Spento.

Qui l'utente sceglie i processori live: 4–7.

### P0.6b: riposo, frequenza e il prezzo del fair server spento

_16 novembre, 285K._ Tre misure.

- **Il fair server spento ha un prezzo** (esperimento E-02, `dawos-starve-test`): con un thread real-time che non cede, un processo normale sullo stesso processore resta fermo 24,09 secondi su 30. Con il fair server acceso, 0,97. Si tiene spento, e il rischio prende il nome **K-04**: la Fase 1 dovrà proteggersi da sola.
- **La frequenza** dei processori live è fissata a 4,6 GHz (`dawos-freq-sweep`).
- **Gli stati di riposo** (esperimento E-01, `dawos-wakeup`): lo stato C1E costa 5,7–6,3 µs in più a ogni risveglio, lo stato C1 0,1–0,3 µs, non riposare affatto 37–38 watt. Si sceglie **C1** (ADR 0009).

### P0.6c: i gruppi di controllo e il driver grafico

_17 novembre, 285K._ Si aggiorna il firmware della scheda madre e si rimisura tutto. Si verificano le regole dei gruppi di controllo (`dawos-cgroup-test`, esperimento E-03) e il driver grafico `xe` (E-04).

Il fatto da ricordare è un errore nostro. I processori non live giravano più piano del dovuto, e per due giorni la colpa è stata data al limite di potenza, a un'impostazione del firmware, al fissare la frequenza: **tutte ipotesi sbagliate**. Era una riga di `dawos-tune`, ereditata dal progetto iniziale, che dava la preferenza «prestazioni» ai soli processori live.

### P0.6d: quanto vale un E-core, e il disco cifrato

_17 novembre, 285K._ Due esperimenti e una scoperta.

- **E-06** (`dawos-dspbench`): su codice audio vettoriale un E-core vale 0,51–0,59 di un processore live, un P-core dell'altro dominio 1,13–1,17. Ne segue che la sessione di riferimento occuperebbe il 64–70 % del dominio anticipativo: la soglia del requisito R-04 per quel dominio passa dal 60 al 75 %.
- **E-05** (`dawos-stream-test`): leggere e scrivere tracce da cartelle cifrate. Con la cifratura fatta dalle code di lavoro del kernel i processori live vedevano ritardi di 57,75 µs, sopra il limite; con le opzioni che la tengono fuori da quelle code, il problema sparisce.
- **A-33**: un risveglio lento dei processori live, che si presentava quando i P-core dell'altro dominio stavano a bassa frequenza. Rimedio: anche quelli a frequenza fissa, al massimo.

### P0.6e: la configurazione ferma

_17–18 novembre, 285K._ Si chiudono i punti aperti e si **ferma la configurazione**: da qui alla campagna non si cambia più nulla.

Viene scritta una regola che vale ancora: tutto ciò che fa riscrivere al kernel il proprio codice (caricare un modulo, accendere una traccia) interrompe **tutti** i processori, anche gli isolati. Caricare i moduli della virtualizzazione costava circa 4200 interruzioni per processore live.

E c'è l'errore più serio della fase: uno strumento stampava gli indirizzi dei risolutori DNS, e uno di quelli conteneva l'indirizzo hardware della scheda di rete. È finito in un commit. Il commit è stato rifatto, ed è nato `tools/check-private.sh`, che da allora controlla ogni file prima che entri nel repository.

### P0.7: la campagna di 24 ore

_18–19 novembre, 285K._ Ventiquattro ore di `rtla timerlat` sui quattro processori live, un campione ogni 250 µs, mentre gli altri venti processori lavorano a fasi.

| Che cosa | Valore |
| --- | --- |
| Campioni | 1 382 299 704 |
| Ritardo medio | 2,03 µs |
| Uno su centomila oltre | 5,75 µs |
| **Massimo** | **20,70 µs** (limite: 50) |
| SMI, interventi termici, interruzioni di periferiche sui processori live | 0, 0, 0 |

Superato. Ma a fine corsa lo script del verdetto ha scritto `FAIL`: non sapeva leggere un conteggio a nove cifre. Il verdetto è stato rifatto dai dati, e il primo conservato accanto.

Restava una **coda**: sei risvegli sopra i 20 µs, tutti nella fase di carico pieno, senza spiegazione.

### P0.8: la chiusura della fase

_19 novembre._ Il rapporto (`docs/misure/fase-0/rapporto.md`) e una decisione che dà forma alla Fase 1: **processori live senza kernel** (ADR 0021). Avendo visto che ogni ingresso nel kernel è un'occasione di ritardo, il motore dovrà entrarci una volta sola per ciclo.

## La Fase 1: il motore

Dal 21 novembre 2026, in corso. La fase ha nove criteri di accettazione; in breve: la latenza del giro sotto 10 ms e ripetibile (1), nessun xrun nella campagna (2), il margine misurato (3), risvegli sotto 50 µs (4), nessuna chiamata di sistema nel calcolo (5), la protezione K-04 nei tempi (6), il grafo su 1–4 processori con scambio senza discontinuità e carico calibrato (7), le decisioni su kernel e driver (8), la chiusura (9).

### P1.0: il raccordo, e la coda spiegata

_21 novembre, 285K._ Prima di cominciare il motore si torna sulla coda della campagna. L'ipotesi di partenza (la frequenza della parte comune del processore) non ha deciso nulla; l'indagine ha trovato altro: **la grafica integrata, accesa dal firmware perché c'era uno schermo collegato, e lasciata senza driver**.

Con il driver `xe` caricato a ogni avvio (ADR 0022), le 24 ore rifatte danno un massimo di **6,71 µs contro 20,70**, e uno su centomila oltre 3,00 µs contro 5,75.

![Barre del ritardo di risveglio massimo in quattro misure lunghe, tutte sotto il limite di 50 microsecondi](img/risveglio.svg)

**Figura 4.1.** Il ritardo di risveglio peggiore in quattro misure lunghe. La scoperta di P1.0 lo ha portato da 20,70 a 6,71 µs.

Nello stesso passo: la verifica del firmware a ogni avvio (il campo `firmware=` del rapporto) e la prima prova con la Scarlett, che suona e registra per 23 minuti senza interruzioni mentre il ritardo sui processori live non supera 5,63 µs.

### P1.1: il progetto del ciclo

_21 novembre, solo carta._ Nessun codice: si decide com'è fatto il ciclo. Le due fasi (attesa e calcolo), il bilancio di calcolo con un margine di 150 µs, il **cane da guardia** con i thread di riserva e systemd come seconda linea, chi sveglia i thread (decisione D-26: tutti aspettano la scheda). I tempi della protezione sono fissati qui, prima di misurarli.

Il documento ha una sezione «che cosa non so». Una delle voci (se più thread possano aspettare la stessa scheda con la stessa chiamata) si rivelerà falsa due volte, in P1.4 e in P1.6b.

### P1.2: lo scheletro del motore

_21–22 novembre, PC e 285K._ Il primo `dawos-engine`: tre crate Rust, un thread su un processore live che fa un ciclo ogni 2,67 ms seguendo un timer (la sorgente `null`), senza scheda.

In un minuto: 22 500 cicli, nessun periodo perso, ritardo di risveglio tra 1,35 e 5,38 µs con media 1,55. È lo stesso numero che dava `timerlat` nella Fase 0: il motore, da fermo, non aggiunge nulla.

### P1.3: il ciclo e la protezione

_21–22 novembre, 285K._ Un thread per ogni processore live, il bilancio di calcolo, il cane da guardia. La prova è `dawos-k04-test`: cinque casi con guasti fatti apposta.

Nel caso del nodo che non ritorna: il blocco è visto dopo **8,00 ms**, il processore è libero dopo 8,03, la riserva è al lavoro dopo 10,67. Tutti dentro i limiti. Spostare via il thread bloccato prende 30 µs.

La serie di misure sul margine, invece, non ha dato il numero che cercava, e ha smentito due previsioni. Se n'è ricavato che cosa il margine protegge davvero: non i thread del kernel, ma la consegna dell'audio; e deve essere più lungo del nodo più lungo.

### P1.4: la scheda

_22 novembre, 285K con la Scarlett 18i20 di seconda generazione._ Il motore apre la scheda con ALSA. Nascono gli strumenti che servono ancora oggi: il **tono**, l'**ascolto** con la quota, la **copia** da ingresso a uscita, `dawos-audio-test`, e la scheda di software per la macchina virtuale.

È stato il passo più lungo, dieci parti, quasi tutte diagnosi.

- La prima prova è fallita 0 casi su 5: **il cavo era nell'ingresso sbagliato**.
- Gli xrun a 96 e 192 kHz non erano un difetto del motore: l'interfaccia, dopo un cambio di frequenza, ci mette secondi ad assestarsi (punto aperto A-57). Da qui il giro di assestamento e il **riscaldamento** non giudicato.
- Compaiono gli **slittamenti**: il segnale si sposta di qualche campione senza che nessun contatore lo dica (rischio K-08, punto A-58). Tre ipotesi cadute una dopo l'altra.
- Aspettare la scheda in più thread con la stessa chiamata non funziona: per ora un thread solo (A-56).

Decisioni dell'utente: **tre periodi** nel buffer invece di due, e il primo minuto non giudicato. Accettazione: 30 minuti, nessun xrun e nessuno slittamento dopo il primo minuto.

### P1.5: la latenza

_23 novembre, 285K, seconda generazione._ Si misura il requisito R-01 con due strumenti nuovi: il **conteggio** (ogni campione porta il suo numero: giro dentro l'interfaccia, esatto al campione) e le **raffiche** (rumore riconosciuto per correlazione: giro per il cavo, convertitori compresi).

La forma del buffer scelta è **`96:3`** (decisione D-14): periodi da 2 ms, tre nel buffer. Su cento avvii per frequenza:

| Frequenza | Giro per il cavo |
| --- | --- |
| 44,1 kHz | 7,37–7,84 ms |
| 48 kHz | 6,00–7,27 ms |
| 96 kHz | 5,57–6,71 ms |
| 192 kHz | 5,46–6,58 ms |

R-01 rispettato. Due cose imparate: **due periodi non reggono** con nessuna lunghezza (con `64:2` metà dei campioni torna fuori posto senza un solo xrun segnalato); e il giro **non è lo stesso a ogni avvio** dei flussi (A-59).

### P1.6a: il registro di ogni ciclo

_23 novembre, 285K._ Ogni thread scrive una riga da 64 byte per ciclo in un anello senza lucchetti; un thread non real-time le legge. Costo: non misurabile. Record persi: nessuno su quasi un milione di cicli.

Con il registro si chiude subito un mistero di P1.5, i «periodi saltati senza xrun» (A-61): **non era il thread, era la scheda**. Il driver riceve l'audio a blocchi di un millisecondo, e ogni 155,2 secondi il confine del periodo scivola di un blocco, perché l'orologio dell'interfaccia e quello del bus USB differiscono di 6,44 parti per milione.

### P1.6b: tutti i thread sulla scheda

_23 novembre, 285K._ Gli altri thread live devono svegliarsi insieme a quello che tiene la scheda. Il primo tentativo (tutti in attesa sullo stesso flusso) fallisce: chi segue prende 13 000 cicli su 30 035. Il secondo funziona: ognuno dorme su un **timer che il kernel lega al flusso della scheda**, e prende il numero del ciclo da ciò che il primo pubblica in memoria.

Risveglio medio 7,6–7,8 µs, massimo 14,49; meno di un microsecondo tra il primo thread sveglio e l'ultimo.

### P1.6c: chi entra nel kernel

_24 novembre, 285K._ Il motore impara ad accendere una traccia del kernel sui propri processori e ad assegnare ogni evento a una fase del ciclo (`--kernel-entries`).

- **Zero chiamate di sistema nella fase di calcolo in 2 400 654 cicli**, e due per ciclo fuori: il criterio 5, per la prima volta misurato.
- Il punto A-55 (perché con quattro thread il risveglio è 7,5 µs e non 3) ha un nome: il thread dell'interruzione USB tiene un lucchetto del flusso proprio nell'istante in cui il thread live lo chiede. Spiegato e accettato.
- I timer dei thread live venivano spostati su un altro processore: con `kernel.timer_migration=0` i risvegli lenti spariscono.

### P1.6d: far rispettare la regola

_24 novembre, 285K._ Da «non abbiamo visto chiamate di sistema nel calcolo» a «se ce n'è una, viene fermata»: **Syscall User Dispatch**. La prova: 24 025 chiamate fatte apposta, 24 025 fermate, riconosciute ed eseguite, senza un xrun. Ognuna costa 1,2 µs; quando nessuno chiama, il meccanismo non costa nulla di misurabile.

### P1.6e: il margine e le due ore

_24 novembre, 285K._ La serie sul margine, rifatta con la scheda: al 120 % di carico **nessun xrun con nessun margine da 400 a 50 µs**. La previsione diceva xrun da 150 µs in giù. Il margine resta 150 µs, e si sa che lo decide la durata dei nodi, non la scheda.

Poi due ore sotto il carico della campagna: 14,4 milioni di cicli, **nessun xrun, nessuno slittamento, nessuna chiamata di sistema nel calcolo**, risveglio peggiore 15,81 µs. Ciò che ancora entra nei processori live sono 72 chiamate da altri processori all'ora (`do_sync_core`), meno di 2 µs l'una.

### P1.12a–c: la Scarlett di quarta generazione

_24–25 novembre, 285K._ Arriva l'interfaccia nuova e il passo, previsto per dopo, viene anticipato.

- **P1.12a**: la quarta generazione si comanda con un programma, `fcp-server`, che entra nell'immagine con il firmware. Aggiornato il firmware, i controlli passano da 693 a 959: per il motore è quasi un'altra scheda.
- **P1.12b**: i file dello «stato noto» e l'anello di prova dentro l'interfaccia. La prima prova: 0 su 8, due volte. Di nuovo il cavo.
- **P1.12c**: latenza e due ore, rifatte.

| Frequenza | Giro per il cavo, quarta generazione | R-01 |
| --- | --- | --- |
| 44,1 kHz | 9,66–10,93 ms | no |
| 48 kHz | 9,21–10,23 ms | no |
| 96 kHz | 8,71–9,72 ms | sì |
| 192 kHz | 8,55–9,67 ms | sì |

![Intervalli di latenza per frequenza sulle due interfacce, con il limite di 10 millisecondi](img/latenza.svg)

**Figura 4.2.** La latenza del giro per il cavo sulle due interfacce. La quarta generazione supera il limite a 44,1 e 48 kHz.

Il giro è 3,1 ms più lungo che sulla seconda generazione, e **R-01 non è rispettato a 44,1 e 48 kHz** (punto aperto A-69, rinviato al passo sul driver). La regola trovata: giro = buffer + una costante del driver, 3,4–3,7 ms qui contro 0,4–0,5 là.

Le due ore passano senza xrun né slittamenti. Ma lo strumento contava 44 «risvegli da 50 µs in su» che non erano risvegli: undici volte all'ora il driver annuncia un periodo un millisecondo prima del solito, mentre i thread stanno ancora calcolando (A-68). Da qui parte P1.7b.

La quarta generazione diventa l'interfaccia del resto della fase.

### P1.7a: il grafo sulla carta

_25 novembre, PC._ Il grafo fuori dal tempo reale: il formato del file, i controlli, la compilazione, l'assegnazione di ogni nodo a un thread (decisione D-10: **statica**, ADR 0025). Il comando `dawos-engine graph FILE` stampa ciò che il compilatore prevede.

Due cose imparate scrivendolo: assegnare nodo per nodo sparpaglia le tracce tra i processori per un guadagno sulla carta del 3 %, quindi si assegna **per segmenti**; e usare tutti i thread può allungare il ciclo, quindi il compilatore prova con uno, con due, e tiene il programma più corto.

### P1.7b: il bilancio dall'inizio vero del ciclo

_25 novembre, 285K._ La conseguenza di A-68. Il bilancio di calcolo si conta dall'**inizio vero** del ciclo, non dall'istante in cui il periodo era annunciato; e i cicli **partiti indietro** si contano a parte dai risvegli.

Scrivendo la prova è venuto fuori che la regola decisa era incompleta: un thread in sovraccarico sarebbe rimasto ogni ciclo un po' più indietro, fino a mangiarsi tutta la riserva del buffer. È stato aggiunto un terzo limite (mezzo periodo dopo la fine del proprio periodo).

All'85 % di carico, dopo uno scatto anticipato: nessun ciclo tagliato (con la regola vecchia uno), tre cicli partiti indietro, nessun «risveglio tardivo» finto.

### P1.7c: il grafo nel ciclo

_25 novembre, 285K._ I thread eseguono davvero i nodi, aspettandosi con l'**attesa attiva**; buffer e stato dei nodi dietro lucchetti solo tentati; i campioni in virgola mobile.

- Il caso `relay`: il conteggio passato da un thread all'altro attraverso quattro thread per tre minuti. **8 640 172 campioni al loro posto, nessuno fuori posto.**
- Lo stesso grafo su 1, 2, 3 e 4 thread: 289,38, 147,13, 101,41 e 77,59 µs, contro 290,16, 147,10, 100,96 e 77,95 previsti dal compilatore. **Entro mezzo microsecondo**; accelerazione 3,73 su quattro.
- Le attese tra thread durano meno di un microsecondo.

In questo passo i nodi di carico non calcolano: aspettano il tempo che dichiarano. Dice quindi quanto costa il grafo in sé, non il calcolo.

### P1.7d: il carico vero

_25 novembre, 285K._ Il carico di riferimento diventa calcolo vero: cascate di filtri passa-tutto in AVX2, calibrate sul 285K. Arrivano i bit FTZ e DAZ, il tempo misurato di ogni nodo, e lo strumento `tools/graph-calibrate.sh`.

| Che cosa | Misurato |
| --- | --- |
| Parte fissa, uno stadio, un ritocco | 1,922, 1,845 e 0,207 ns per frame |
| Le tre classi a 96 kHz, ricostruite | 10,3, 40,7 e 150,3 ns per frame (obiettivo 10, 40, 150) |
| Lo stesso tipo di filtro in C (`dawos-dspbench`) | 1,622 ns per stadio |
| Un carico alimentato con numeri denormalizzati | 9,9 ns per frame con FTZ e DAZ, 691 senza |
| `tracks.graph` su 1–4 thread | 289,87, 149,63, 103,17 e 79,67 µs; accelerazione 3,64 |

Due cose non previste: lo stadio costa il **14 % più** del nucleo in C (c'è una copia tra registri in più nella catena), e il costo per frame **dipende dalla lunghezza del blocco** (1,66 ns a 96 frame, 1,95 a 384). Tutte e due nel punto aperto A-71.

Lungo la strada: l'immagine compilava il motore con un livello di ottimizzazione diverso da quello scritto nei sorgenti (corretto, con una decisione dell'utente); e una volta, nella macchina virtuale dell'utente, i thread del motore non sono partiti in tempo, senza che si sia capito perché (A-70).

### P1.7e: un grafo al posto di un altro

_25 novembre, 285K._ Lo scambio del grafo mentre il ciclo gira. Due «posti» per un grafo; quello nuovo si costruisce nel posto libero, fuori dal tempo reale; si nomina un ciclo tre periodi più avanti, e da quel ciclo tutti i thread eseguono il nuovo. Decisioni dell'utente: lo stato passa **per nome del nodo**, e lo scambio per ora lo chiede **la riga di comando**, per le prove.

La prova è il caso `swap`: il conteggio attraverso due grafi che si scambiano ogni secondo, con una linea di ritardo che deve conservare il suo contenuto da un grafo all'altro. Se uno scambio perde o inventa anche un solo campione, il conteggio lo dice.

| Che cosa | Misurato | Atteso, scritto prima |
| --- | --- | --- |
| Scambi in tre minuti | 179 | Circa 180 |
| Giro del conteggio | 1012 campioni | 1012: i 916 di `relay` più i 96 della linea di ritardo |
| Campioni al loro posto | 8 642 668, **nessuno fuori posto** | Nessuno fuori posto |
| Costruire un grafo nuovo | 20 µs in media | 100–200 µs |
| Dall'offerta a tutti i thread sul grafo nuovo | 5,4 ms | Circa 6 ms |

![Barre della durata del ciclo prevista e misurata su uno, due, tre e quattro thread](img/thread-1-4.svg)

**Figura 4.3.** Lo stesso grafo su 1–4 thread, con i costi misurati scritti nei sorgenti: la previsione regge su un thread e si allarga con il numero dei thread.

Lo scambio fa ciò che deve. Ma la prova audio ha dato **dieci casi su undici**: in un caso che non c'entra con il grafo la scheda ha rifiutato una volta un periodo in uscita, una **scrittura corta**. Cercando nei file della giornata ne sono saltate fuori altre due, in righe che la prova non giudicava e che nessuno aveva guardato. Tutte e tre sembrano cadere all'avvio dei flussi _(ipotesi)_: è il punto aperto A-72.

Decisioni dell'utente: le scritture corte del riscaldamento si contano a parte, come gli xrun; il motore annota quando capita la prima; la prova audio si rifà, e il passo si chiude con quella.

La seconda misura: undici casi su undici, lo scambio identico alla prima (1012 campioni, 8 642 764 al loro posto, nessuno fuori posto). E una scrittura corta, in un altro caso, questa volta con lo strumento acceso: **al periodo 1 dopo l'avvio dei flussi, a un millisecondo dall'inizio, zero frame presi su 96**. È ciò che l'ipotesi diceva. In tutta la giornata, quattro su 52 avvii a 48 kHz. Il perché è del passo sul driver.

### P1.7f: il nodo che non ritorna

_25 novembre, 285K._ La protezione K-04 incontra il grafo. Un nodo che smette di ritornare viene **abbandonato** dal cane da guardia: silenzio da subito per chi lo aspettava. Poi il motore toglie il nodo dalla descrizione, ricompila e scambia: il nodo sparisce.

Il problema vero del passo è ciò che il thread bloccato **si tiene**: lo stato del nodo, i buffer su cui lavorava, e il grafo intero. Nessuno dei tre gli si può togliere. Le risposte: il nodo non lo chiede più nessuno; i buffer diventano silenzio per chi li legge; e il grafo si tiene con un riferimento contato, così il thread bloccato si porta via il suo senza fermare gli scambi degli altri.

La prova è un nodo fatto apposta, la **trappola** (`trap`), che dopo dodici secondi non ritorna più. Sta su un thread; il conteggio passa da altri due. | Che cosa | Misurato | Atteso, scritto prima | Limite |
| --- | --- | --- | --- |
| Il cane da guardia se ne accorge | 6,97 ms | 6,0–8,5 ms | 8,5 ms |
| La riserva è al lavoro | 8,00 ms | Entro 12 ms | 50 ms |
| Il grafo senza il nodo è in uso | **16,14 ms** | 16–27 ms | 500 ms |
| Campioni del conteggio | 1 823 402 al loro posto, **nessuno fuori posto** | Nessuno fuori posto | — |

Un nodo che muore su un thread non è costato un campione a ciò che girava sugli altri, e non c'è stato un xrun.

Il primo giro si è fermato alla macchina virtuale dell'utente, quella sera molto più lenta del solito: la trappola, che contava i cicli e non il tempo, non è mai scattata (corretto), e un thread del motore non è partito in tempo, per la seconda volta in un giorno (A-70: ora, dove il tempo non è tenuto, ha tre secondi in più e il rapporto dice di quanto ha tardato).

Scrivendo il passo è caduta una frase del progetto di P1.1: la «dissolvenza» verso il silenzio. Non si può sfumare un suono che manca già da tre periodi.

### P1.7g: l'accettazione del grafo

_25 e 26 novembre: superato, con l'ora di scambio fatta due volte._ Il criterio 7 chiede tre cose: lo stesso grafo su 1–4 processori con accelerazione e percorso critico misurati, lo scambio senza discontinuità, il carico calibrato. Sono già state misurate tutte, ma ognuna in un passo e con un'immagine diversa. Qui si rifanno sulla stessa immagine, senza toccare il motore, e uno script ne ricava un verdetto.

Decisioni dell'utente: solo l'accettazione, senza codice nuovo; e lo scambio per **un'ora**, sotto il carico della campagna, come le altre accettazioni. Le soglie sono scritte prima della misura.

Ciò che non si sapeva prevedere, ed era scritto: quante volte, in un'ora di scambi, liberare la memoria di un grafo vecchio manda un'interruzione ai processori live. La traccia del kernel non aveva mai guardato uno scambio.

La prima misura: tutte le soglie rispettate. Le tre classi entro lo 0,5 %; il grafo a 96 kHz su quattro thread al 7,2 % dal previsto, accelerazione 3,56; nell'ora 3659 scambi e **351 361 864 campioni al loro posto, nessuno fuori posto**. E la risposta alla domanda aperta: dodici ingressi nel kernel durante il calcolo, tutti per svuotare la TLB, in due soli istanti, subito dopo uno scambio. Non migliaia; ma nemmeno zero, ed è il punto aperto A-75.

L'ora però è cominciata due minuti prima del carico della campagna, che era già finita ed è stata rilanciata. L'utente ha deciso di rifarla. Lo strumento stampava «la campagna non girava all'inizio» senza giudicarlo: ora lo giudica, e può rifiutarsi di partire.

La seconda ora, il 26 novembre, sotto il carico dall'inizio alla fine: 3659 scambi, **351 362 246 campioni al loro posto, nessuno fuori posto**, nessun xrun, risveglio peggiore 14,85 µs. **Il criterio 7 è raggiunto**, e con lui il passo P1.7 è chiuso.

| | Prima ora | Seconda ora |
| --- | --- | --- |
| Campagna all'inizio | non girava | girava |
| Traffico di rete, per senso | 4,5 GB | 95 GB |
| Giro del conteggio | 1912 campioni | 1914 |
| Campioni fuori posto | 0 | 0 |
| Pulizie della TLB nel calcolo, per processore live | 3 | 3 |
| Pulizie del predittore (`__bpf_arch_ibpb`), per processore live | 10 | 38 |

Tre cose che il confronto ha insegnato.

- **Il giro non è una costante.** 1912 in un'ora, 1914 nell'altra, fermo dall'inizio alla fine di ognuna: dipende da come partono i due flussi della scheda. Avevo scritto «previsione sbagliata» per due campioni che sono solo un altro avvio.
- **Le pulizie della TLB sono tre per processore in tutte e due le ore**, con un carico intorno venti volte diverso sulla rete. Non è il caso: è qualcosa che il processo fa a un punto fisso della sua corsa. Quando, nella seconda ora, non si sa: il rapporto elenca solo le prime dodici righe, ed erano di un altro tipo (A-75).
- **Uno degli ingressi nel kernel ha finalmente una causa.** `__bpf_arch_ibpb` è la pulizia del predittore dei salti che il kernel fa su tutti i processori quando carica un programma BPF classico; e a caricarli, qui, è con ogni probabilità il server SSH a ogni connessione. Le connessioni le fanno i nostri strumenti di misura: più traffico di rete, più pulizie (A-76).

### P1.8a: dove stanno i tre millisecondi

_26 novembre: misurato._ Sulla Scarlett di quarta generazione il giro per il cavo è 10,2 ms a 48 kHz, due decimi sopra il limite, e sotto il buffer ci sono 3,5 ms che nessuna forma provata ha toccato. Il passo P1.8 è quello del driver, e l'utente ha scelto di cominciare da qui: capire dove stanno.

Il sorgente del driver dice due cose. La prima era nota: con un'interfaccia a retroazione implicita la modalità a bassa latenza è esclusa, e i campioni vengono copiati in un blocco USB quando il blocco si prepara, non quando parte. La seconda no: **la lunghezza dei blocchi dipende dal periodo che il motore chiede**. Con il periodo di 2 ms usato finora sono blocchi da un millisecondo, in entrata e in uscita; con un periodo di un quarto di millisecondo sono un pacchetto solo, 125 µs.

Tutte le forme provate fin qui avevano periodi di un millisecondo o più: per questo la «costante» sembrava non dipendere dalla forma.

Nel motore è entrata un'opzione sola, `--slices`: il driver riceve un periodo più corto, il motore si sveglia una volta per ciclo come prima. Per ora con un thread, perché gli altri si sveglierebbero a ogni periodo del driver.

Il primo giro si è fermato, ancora una volta, alla macchina virtuale dell'utente; ma non per il codice nuovo. È fallito il caso più vecchio di tutti: il thread che tiene la scheda stava recuperando un xrun quando il giro è finito, e il motore lo ha preso per bloccato. Una corsa che c'era dal passo P1.4 e che serve una macchina molto lenta per vedere.

La previsione, scritta prima: con otto fette il giro si accorcia tra 0,9 e 1,75 ms, e a 48 kHz scende sotto i 10 ms; a 44,1 è al limite. Se non si accorcia, i tre millisecondi sono dell'interfaccia e questa strada è chiusa.

La misura ha dato una terza risposta, che non avevo messo in conto.

| Fette | Giro per il cavo a 48 kHz, al massimo | Che cosa succede |
| --- | --- | --- |
| 1 (com'era) | 10,23 ms | — |
| 2 | 10,21 | Quasi nulla; ogni tanto un avvio mezzo millisecondo più corto |
| 4 | **9,73** | Mezzo millisecondo in meno a tutte le frequenze, pulito in due minuti |
| 8 | — | Il bus porta due pacchetti su tre: il ciclo dura 3 ms invece di 2, metà dei campioni fuori posto, e ALSA non conta un xrun |

Il modello era sbagliato: avevo ragionato come se un campione aspettasse «un trasferimento» in entrata e uno in uscita. Ma l'uscita insegue l'ingresso trasferimento per trasferimento, e la distanza tra i due flussi sul cavo si decide **all'avvio**: la lunghezza del trasferimento conta solo per come l'avvio va. Nel sorgente del controller USB c'è un candidato per una parte dei tre millisecondi: un flusso che parte a coda vuota è messo in programma da 1,25 a 2,25 ms più avanti.

E lo strumento ha mancato il dato che chiamavo «il più sicuro», i pacchetti per trasferimento letti sul bus: usava un comando, `timeout`, che nell'immagine non c'è.

### P1.8b: leggere il bus

_26 novembre: misurato._ Tre millisecondi restano senza padrone, e stanno in un posto dove il motore non guarda: il bus. L'utente ha scelto di guardarci prima di investire nelle quattro fette.

Il kernel mostra ogni trasferimento USB due volte, quando il driver lo consegna al controller e quando torna, con l'istante di ognuna. Dalla differenza si ricava con che anticipo sul cavo l'uscita viene consegnata: il numero che il sorgente del controller fa sospettare grande.

La domanda conta per un'altra decisione: se quel tempo sta nel driver del controller USB, un driver audio nostro non lo toccherebbe.

Questa volta lo strumento è stato provato prima di consegnarlo, su un bus vero: una scheda audio USB emulata nella macchina virtuale.

In due minuti di misura i tre millisecondi hanno trovato il padrone.

![Il giro dentro l'interfaccia a 48 kHz diviso in buffer, uscita presso il controller USB e resto, con il kernel di serie e con la patch](img/giro-dove.svg)

**Figura 4.4.** Il giro è una somma di tre pezzi. Il primo lo sceglie il motore; il terzo è dell'interfaccia; il secondo, tre millisecondi con il kernel di serie, è del controller USB. Le due righe in basso sono del passo dopo, P1.8c.

Un trasferimento d'uscita resta presso il controller 2,98 ms. Sommato al buffer, quello che avanza per arrivare al giro misurato dal motore è mezzo millisecondo: la stessa costante della Scarlett di seconda generazione. **La quarta non è più lenta: è servita in un altro modo.**

Quei tre millisecondi sono due cose. Una è la durata del trasferimento, un millisecondo. L'altra è l'**anticipo**: il driver del controller vuole ricevere un trasferimento ben prima che parta. Il controller dichiara che gli basta mezzo millisecondo; il driver arrotonda al millisecondo successivo e ne aggiunge un altro per prudenza, e ne vengono due. Con trasferimenti più corti l'anticipo cresce, perché comanda il punto peggiore del millisecondo: ecco perché due fette non davano nulla, e quattro solo metà di ciò che toglievano. Con otto, i dodici trasferimenti del driver audio non bastano a coprire l'anticipo, e il flusso si buca a ogni millisecondo: il «due pacchetti su tre».

La conseguenza più importante non è un numero. Da mesi il progetto si porta dietro una domanda: scrivere un driver audio nostro? Sulla latenza, la risposta è arrivata da dove non la cercavamo: quei millisecondi stanno **sotto** il driver audio, e uno nostro li troverebbe identici.

### P1.8c: la prima patch al kernel

_26 novembre: misurato a macchina ferma._ Sapere dove stanno i tre millisecondi non li toglie. Ma rileggendo il driver del controller è saltata fuori una cosa: la regola del «numero di frame», quella che costa i due millisecondi di anticipo, vale solo per i trasferimenti che non portano un certo segno, «appena possibile». Chi lo porta viene fatto partire dal controller al primo momento utile. Il driver audio di Linux quel segno non lo mette.

L'utente ha scelto di provare: una riga nel driver audio, dietro un interruttore spento di fabbrica, che si accende e si spegne senza riavviare. È la prima volta che il progetto tocca il sorgente del kernel; finora lo aveva solo configurato.

Il rischio è scritto prima della misura, come le previsioni. I due millisecondi di anticipo erano anche un cuscino: se il kernel serviva l'USB con un millisecondo di ritardo, non succedeva nulla. Senza, ogni ritardo oltre un decimo di millisecondo è un pacchetto che manca. Per questo la prova si fa due volte: a macchina ferma, per sapere quanto rende; sotto carico, per sapere se si può usare.

La prima metà è fatta, e ha reso più del previsto.

| A 48 kHz, una fetta | Kernel di serie | Con l'interruttore acceso |
| --- | --- | --- |
| Uscita presso il controller | 2,98 ms | 1,10 ms |
| Giro dentro l'interfaccia | 9,56 ms | 7,79 ms |
| Giro per il cavo, al massimo | 10,23 ms | **8,35 ms** |
| Lo stesso a 44,1 kHz | 10,93 ms | **8,95 ms** |

Per la prima volta la Scarlett di quarta generazione sta sotto i 10 ms a tutte le frequenze, e senza le fette. In ottanta avvii e sedici minuti di suono, nemmeno un campione fuori posto.

Avevo previsto meno: tra 1,5 e 1,8 ms presso il controller, contando come anticipo il mezzo millisecondo che il controller dichiara di volere. Servito «appena possibile», il trasferimento parte nel microframe dopo: l'anticipo è un decimo di millisecondo. La stessa cosa che fa rendere di più la patch fa stringere il rischio: quel decimo è tutto il tempo che il kernel ha per rispondere. A macchina ferma basta sempre. Sotto carico è la prossima misura.

Otto fette restano rotte: la patch tocca solo l'uscita, e l'ingresso ha ancora la sua regola. Non importa più.

### P1.8d: la patch sotto carico

_26 novembre: misurato._ L'utente ha scelto la prova più diretta: la forma di oggi, quattro thread, un'ora sotto il carico della campagna con l'interruttore acceso. Se passa, i cento avvii dell'accettazione.

Lo strumento delle ore ha due giudizi in più, nati dal rischio scritto prima: nessun campione del conteggio fuori posto, e il giro alla fine uguale a quello dell'inizio. Un trasferimento consegnato tardi lascia un buco sul bus, e da lì l'uscita resta indietro per sempre: non è un xrun, ALSA non lo vede, ma il conteggio sì.

La previsione, questa volta, era un fallimento: da uno a cinque slittamenti nei primi minuti, e un giro finale più lungo di qualche microframe. Tre milioni e seicentomila consegne con un decimo di millisecondo di tempo ciascuna, sugli stessi processori che servono disco e rete.

**Non è andata così.** L'ora è passata senza un difetto.

| Un'ora a 96 kHz, quattro thread al 60 %, sotto la campagna | Kernel di serie (P1.12c) | Con l'interruttore acceso |
| --- | --- | --- |
| Giro del conteggio all'inizio | 908 campioni (9,46 ms) | 729 campioni (7,59 ms) |
| Giro alla fine | 908 | 729 |
| Slittamenti, campioni fuori posto, xrun | 0, 0, 0 | 0, 0, 0 |
| Chiamate di sistema nel calcolo | 0 | 0 |

Poi i cento avvii per frequenza, a macchina ferma: tutti misurati, tutti sotto il limite.

| Frequenza | Giro per il cavo, kernel di serie | Con l'interruttore acceso | R-01 (sotto 10 ms) |
| --- | --- | --- | --- |
| 44,1 kHz | 9,66–10,93 ms | 8,91–9,09 ms | **sì** (era no) |
| 48 kHz | 9,21–10,23 ms | 8,21–8,35 ms | **sì** (era no) |
| 96 kHz | 8,71–9,72 ms | 7,84–7,85 ms | sì |
| 192 kHz | 8,55–9,67 ms | 7,67–7,80 ms | sì |

![Intervalli di latenza per frequenza sulla quarta generazione, con il kernel di serie e con la patch, e il limite di 10 millisecondi](img/latenza-patch.svg)

**Figura 4.5.** La quarta generazione prima e dopo la patch. Le barre blu sono anche più corte: da un avvio all'altro il giro cambia meno.

La figura mostra una cosa che non cercavamo. Con il kernel di serie il giro cambiava da un avvio all'altro anche di un millisecondo, perché l'anticipo scelto dal controller alla partenza non era sempre lo stesso; una volta su cento cadeva un millisecondo sotto. Con l'interruttore acceso restano due gruppi a un microframe di distanza (un ottavo di millisecondo), e a 96 kHz uno solo. Per chi registra sopra una base è una buona notizia quanto il numero assoluto: una latenza che non cambia si compensa una volta sola.

Che cosa avevo sbagliato. Avevo trattato il decimo di millisecondo come tutto il tempo disponibile, e avevo dato per certo che sotto carico il kernel ogni tanto tardasse di più. Non avevo misurato né l'una né l'altra cosa, e l'avevo scritto; ma avevo scritto anche `FAIL`. Perché abbia retto non lo so ancora dire con un numero: o il thread che serve l'interrupt dell'USB non tarda mai tanto (ha priorità in tempo reale, e i suoi processori non sono mai pieni), o un ritardo di un microframe viene assorbito dalla memoria dell'interfaccia senza lasciare traccia. Sono due ipotesi. Per distinguerle basta leggere il bus mentre la macchina lavora, come in P1.8b.

Che cosa resta. Un'ora non sono le 24 della campagna, che sarà la conferma. La patch non è ancora adottata: l'interruttore nasce spento, e chi lo accende è una decisione da scrivere. E la domanda sul driver nostro ora ha i numeri per essere chiusa: per stare sotto i 10 ms non serve.

### P1.8e: adottare la patch, e guardare ciò che l'ora non vedeva

_26 novembre: consegnato. 27 novembre: misurato._ Con i numeri di P1.8d l'utente ha preso tre decisioni.

1. **La patch si adotta**, accesa dalla riga di comando del kernel nel profilo della macchina. Nel driver l'interruttore resta spento di fabbrica: un kernel di dawOS a cui nessuno chiede nulla si comporta come quello di tutti.
2. **Il driver audio nostro non si scrive**, almeno in questa fase. La domanda era aperta da prima della Fase 0, e si chiude con una riga di patch al posto di settimane di lavoro. La conferma sarà la campagna di 24 ore.
3. Restano due cose: misurare il margine, e sistemare l'avvio dei flussi.

Le prime due stanno in un registro delle decisioni (l'ADR 0026), con una parte che fino a oggi non era mai servita: le tre condizioni che il progetto si era dato per ogni patch al kernel. Arriva con la misura; si propone a chi mantiene il kernel, quando si può; qualcuno la riporta a ogni versione nuova.

Poi, preparando la misura del margine, ho riletto il driver del controller e ho trovato **un limite della prova appena passata**. Se una consegna tarda più di un decimo di millisecondo, il trasferimento esce un microframe dopo, e da lì tutta l'uscita è 125 µs più tardi sul bus. Ma l'interfaccia ha una sua piccola memoria tra il bus e il convertitore: un campione che arriva un po' più tardi viene suonato nello stesso istante, purché arrivi prima del suo turno. Il giro non cambia, il conteggio non slitta. Cambia solo quando quella memoria si svuota.

Quindi l'ora pulita di P1.8d non dice «nessuna consegna ha tardato». Dice «la memoria dell'interfaccia non si è mai svuotata». È una buona notizia lo stesso, ma è un'altra frase, e la differenza conta per le 24 ore: una riserva che si consuma un pezzo alla volta può durare un'ora e non un giorno.

Sul bus la differenza si vede. Dopo un microframe saltato il tempo che un trasferimento passa presso il controller sale da 1,115 a 1,24 ms e ci resta: lo strumento lo chiama **salto**. La misura di P1.8e è questa: due minuti di bus per caso, sotto il carico della campagna, a contare i salti. E con l'interruttore spento lo stesso strumento dà, per la prima volta, il numero che mi è mancato in P1.8d: di quanto tarda il kernel a consegnare, quando la macchina lavora.

La previsione questa volta è che salti non ce ne siano. La scrivo sapendo che l'ultima era sbagliata nel verso opposto.

**Com'è andata.** La macchina è partita con l'interruttore acceso, e il rapporto d'avvio lo dice. Poi il bus: un minuto per caso a macchina ferma, due minuti per caso sotto il carico.

| A 48 kHz, interruttore acceso | Macchina ferma | Sotto carico |
| --- | --- | --- |
| Trasferimenti d'uscita letti | 59 000 | 119 000 |
| Tempo presso il controller, la metà | 1115 µs | 1120 µs |
| Il più corto (la consegna più tarda) | 1090 µs | 1075 µs |
| Salti | 0 | 0 |
| Slittamenti del conteggio | 0 | 0 |

![Istogramma del tempo dei trasferimenti d'uscita presso il controller a 48 kHz, a macchina ferma e sotto carico, con il limite di 1000 microsecondi](img/margine-consegna.svg)

**Figura 4.6.** Il tempo di ogni trasferimento d'uscita presso il controller (scala logaritmica: ogni riga vale dieci volte quella sotto). Più una barra è a sinistra, più tardi è arrivata la consegna. Il limite è la riga rossa: un trasferimento dura 1000 µs, e sotto non può stare.

Un trasferimento dura mille microsecondi: ciò che avanza è l'anticipo con cui è stato consegnato. Da ferma l'anticipo è intorno a 115 µs. Sotto carico la metà non si muove, e si allunga solo la coda: la consegna peggiore di 238 000 (sommando 48 e 96 kHz) aveva ancora 65 µs. Il carico ne ha mangiati 45 al massimo.

La previsione dei salti era giusta. Altre due no. Con l'interruttore spento i tempi non stanno in un mucchio ma in due, a 30 µs di distanza, anche a macchina ferma: ne conoscevo uno, perché avevo guardato 120 righe. E il kernel tarda meno di quanto temevo: 25–45 µs al peggio, non 40–100.

Due limiti, scritti nell'esito. Il traffico di rete è partito due minuti dopo la lettura, per un comando lanciato dalla cartella sbagliata (i miei comandi non dicevano quale), ed è andato a metà del ritmo dell'ora di P1.8d. E due minuti non sono un giorno: in 24 ore le consegne sono 86 milioni, e la coda oltre una su centomila nessuno l'ha vista. Se continua con il passo che ha nei numeri di oggi, un microframe saltato al giorno non sarebbe una sorpresa.

Da qui l'idea che chiude il sottopasso, e che è la più utile. Un salto lascia il segno: dopo, il tempo presso il controller è 125 µs più lungo, e resta così finché il flusso non riparte. Quindi non serve leggere il bus per 24 ore. Basta leggerlo due secondi all'inizio e due alla fine, e fare la differenza.

### P1.8f: l'avvio, e una patch più stretta

_27 novembre: consegnato e misurato._ Restava un difetto piccolo, visto due giorni prima: ogni tanto, al primo ciclo dopo l'avvio, la scheda non prendeva per intero il periodo che il motore le dava. Una «scrittura corta», una sola, e poi nulla per ore.

Guardando com'è fatto l'avvio si capisce perché, e si capisce anche perché non fa danno. Prima di partire il motore riempie di silenzio tutto il buffer d'uscita: è la riserva che dà il tempo di calcolare. Poi i flussi partono, ma l'uscita di questa interfaccia si muove solo dopo che è tornato l'ingresso. Al primo risveglio del motore l'uscita ha consumato un periodo di quel silenzio, o mezzo, o niente: è una gara tra due lavori su due processori. Se non ha consumato abbastanza, il primo periodo non entra tutto.

| Al primo risveglio l'uscita ha consumato | Posto nel buffer | Che cosa succedeva | Che cosa succede ora |
| --- | --- | --- | --- |
| Un periodo (96 frame) | 96 | Il periodo entra | Lo stesso |
| Mezzo periodo (48) | 48 | Entra la prima metà, la seconda si perde: un buco di 1 ms subito dopo | Entra la **seconda** metà: ciò che segue è continuo |
| Niente | 0 | Il periodo si perde | Lo stesso, e si chiama col suo nome |

In tutti e tre i casi, dopo quella scrittura il buffer è pieno, e dal ciclo dopo tutto è uguale: **la latenza non dipende da chi vince la gara**. Per questo il rimedio non tocca la riserva di silenzio. Cambia solo quale pezzo del primo periodo si lascia andare: la testa, che sarebbe uscita per prima quando nessuno ha ancora sentito nulla, invece della coda. E smette di chiamarsi «scrittura corta», che da qui in poi vuol dire soltanto un difetto.

Scrivendo la modifica ho fatto un errore, e l'ha trovato la prova nella macchina virtuale. Per sapere quanto posto c'è chiedo alla scheda; una scheda che si è appena fermata per un xrun non risponde, e io prendevo la non-risposta per «zero posto, buffer pieno»: il motore saltava la scrittura, e l'xrun veniva scoperto un ciclo più tardi. Nei dettagli della prova c'erano righe impossibili, «144 frame da suonare su 288, 0 scritti, 96 ceduti». Ora chi non risponde non è all'avvio: scrive come sempre, e l'errore esce subito.

Le altre due cose del sottopasso vengono dalle decisioni dell'utente. **La patch al kernel si stringe**: vale solo per i flussi «a retroazione implicita», cioè per il modo in cui lavora la Scarlett di quarta generazione, l'unico in cui è stata misurata. L'altra interfaccia del progetto usa un altro modo, sta già sotto i 10 ms senza patch, e torna sul percorso di tutti. E **le ore di prova leggono il bus** per due secondi all'inizio e alla fine: è il contatore dei microframe saltati nato dall'esito di P1.8e.

**Com'è andata.** Quattrocento avvii, cento per frequenza: nessuna scrittura corta, gli stessi numeri di latenza di prima, e la patch ristretta che sulla quarta generazione non cambia nulla, com'era previsto. A 48, 96 e 192 kHz il primo periodo è entrato intero trecento volte su trecento. La gara che avevo descritto con tanta cura, lì, non si è vista.

Poi c'è l'avvio numero 7 a 44,1 kHz.

| | Gli altri 99 | L'avvio 7 |
| --- | --- | --- |
| Frame da suonare al primo risveglio | 155 o 156 | 288: il buffer pieno |
| Frame ceduti | 0 | 96: il periodo intero |
| Giro dentro l'interfaccia | 367–374 campioni | 317 |

Nella tabella qui sopra avevo scritto, in grassetto, che la latenza non dipende da chi vince la gara. L'unico avvio in cui la gara è stata persa ha il giro più corto di 50 campioni, un millisecondo e un ottavo. La frase era sbagliata, e non stava nemmeno tra le previsioni: la davo per dimostrata.

Dove stava l'errore è istruttivo. Il ragionamento era: «dopo la prima scrittura il buffer è pieno in tutti i casi, quindi il regime è lo stesso». È vero per ciò che il motore **vede**. Ma il motore, all'avvio, vede una posizione dell'uscita che il kernel aggiorna solo a periodi interi. Se l'uscita è partita con un trasferimento di ritardo, al primo risveglio ha consumato meno di un periodo, e il kernel dice ancora «non ha consumato nulla, è pieno». Il motore cede un periodo che in parte ci sarebbe stato.

E qui il difetto piccolo ne spiega uno grande. Dal passo P1.5 il progetto si porta dietro una stranezza: una volta ogni tanto, un avvio ha la latenza più corta di un millisecondo esatto (punto aperto A-59). Con il conto di sopra viene proprio un millisecondo, a tutte e quattro le frequenze, al campione: 96 frame ceduti, meno il trasferimento di ritardo dell'uscita. È un'ipotesi, vista in un avvio solo; ma è la prima che fa tornare tutti i numeri raccolti in cinque giorni.

Il resto è andato come previsto. Il primo giro dopo un cambio di frequenza non si muove in cinque minuti, a nessuna frequenza: l'allungamento a gradini visto sull'altra interfaccia qui non c'è. E le ore di prova hanno letto il bus accanto al motore senza disturbarlo: 1105 µs all'inizio, 1105 alla fine.

### P1.8g: restituire il silenzio

_27 novembre: consegnato e misurato._ L'utente ha scelto di rimettere l'avvio corto al suo posto prima di chiudere il passo.

Il rimedio viene da una domanda semplice: che cos'ha un avvio normale che quello corto non ha? La risposta è nei primi quattro cicli di un avvio qualunque, che dal sottopasso prima il motore annota: dopo ogni scrittura, **i frame che l'uscita tiene più quelli che l'ingresso deve ancora dare fanno sempre lo stesso numero**, un buffer d'uscita. È il silenzio messo all'inizio, che gira ma non cambia. All'avvio corto ne manca un pezzo: il periodo ceduto.

Quindi: il periodo che non entra **suona come silenzio**, e il silenzio che al momento non entra resta un debito, pagato prima del periodo dopo. Chi ascolta non sente differenza (all'avvio non c'è ancora nulla da sentire); il conto torna.

Due cose di metodo, più interessanti del rimedio.

**Una misura deve poter fallire.** L'avvio corto capita una volta su qualche centinaio. Fare altri cento avvii e non vederlo non direbbe nulla: non l'avevamo visto nemmeno in quattrocento, due giorni fa. Così il motore ha due opzioni che servono solo alla prova. Una **provoca** il caso a ogni avvio. L'altra **spegne** il rimedio. Con la prima il giro deve essere quello di sempre; con tutte e due deve essere un periodo più corto. Se il secondo lancio desse il giro di sempre, sapremmo che è la misura a non vedere, non il rimedio a funzionare.

**Un errore trovato sulla carta.** La prima regola che avevo scritto era «restituisci silenzio finché il buffer è pieno». A 48 kHz è giusta. A 44,1 kHz no: lì un periodo arriva con 37 frame più del necessario, e per qualche ciclo il motore li smaltisce spostandoli dall'ingresso all'uscita. Se l'uscita è già piena di silenzio restituito, quei frame non trovano posto, e vengono tre scritture corte vere. L'ho visto scrivendo la tabella dei quattro cicli per la guida, prima di costruire l'immagine. La regola giusta lascia il posto a ciò che aspetta in ingresso.

**Com'è andata.** Per una volta, come scritto.

| Giro dentro l'interfaccia, in campioni | 44,1 kHz | 48 kHz | 96 kHz | 192 kHz |
| --- | --- | --- | --- | --- |
| Avvii normali | 367–374 | 368–375 | 728–729 | 1448–1473 |
| Avvio provocato, silenzio restituito | 367–374 | 368–375 | 728–729 | 1448–1473 |
| Avvio provocato, rimedio spento | 271–279 | 272–279 | 536–537 | 1065–1089 |

La seconda riga uguale alla prima dice che il rimedio funziona. La terza, più corta di un periodo esatto, dice che la misura l'avrebbe visto se non funzionasse. E a 44,1 kHz, il caso su cui credevo meno, i primi cicli tornano identici a quelli di un avvio normale dal terzo in poi: 171 frame da suonare, poi 179, come nella tabella da cui era nata la correzione.

Resta scritto ciò che la misura non dice. L'avvio corto **vero**, quello che capita da solo, non si è ripresentato in quattrocento avvii: il rimedio è provato sul caso costruito, non su quello che l'ha fatto nascere. Se la mia spiegazione di quell'avvio fosse sbagliata, il silenzio restituito potrebbe allungarlo invece di sistemarlo. Il motore scrive a ogni avvio che cosa ha fatto, e la campagna lo vedrebbe.

### P1.8, a conti fatti

Il passo era partito il 26 novembre con una domanda, «perché questa interfaccia ha tre millisecondi di troppo?», e con un'ipotesi di lavoro costosa, scrivere un driver audio. In due giorni e sette sottopassi è finito così:

- i tre millisecondi non erano del driver audio ma di quello del controller USB, e due se ne vanno con **una riga**;
- quella riga è la prima modifica del progetto al sorgente del kernel, sta dietro un interruttore, e vale solo dove è stata misurata;
- il driver nostro **non si scrive**;
- l'avvio dei flussi, che aveva tre punti aperti, ne ha uno chiuso e due spiegati.

Le previsioni sbagliate del passo sono state più di quelle giuste, e quasi tutte nello stesso verso: troppo prudenti sui tempi del kernel, troppo sicure su ciò che sembrava ovvio. Le tre che hanno fatto più strada sono nate da un errore: l'ora «pulita» che non poteva vedere ciò che cercava, la frase data per dimostrata, la regola corretta scrivendo una tabella.

### P1.9a: chi chiama i core live

_27 novembre: consegnato. 27 e 28 novembre: misurato, due volte._ Il passo sul kernel aveva, dal progetto iniziale, una risposta pronta e pesante: portare nel nostro kernel una serie di patch che altri stanno ancora discutendo, per rinviare certe interruzioni dei core live. L'utente ha scelto di cominciare da un'altra parte: **sapere da dove vengono** quelle interruzioni.

Il motore le vede arrivare, e da qualche passo le sa anche nominare. Sono di tre tipi: il kernel che ha riscritto un pezzo del proprio codice; un programma BPF «classico» caricato da qualcuno, per cui ogni processore deve dimenticare le sue previsioni dei salti; un processo che ha restituito memoria. Costano due microsecondi l'una. E a macchina ferma, senza nessuno collegato, **sono zero**.

Quest'ultimo fatto è il più importante, perché dice che non vengono dal kernel in sé: qualcuno le provoca. Ma chi? Il motore sta sul core che riceve; chi manda sta su un altro core, in un altro programma. Il kernel però ha un evento anche per quel lato, e sa attaccarci la pila delle chiamate. Lo strumento nuovo lo accende per i soli core live e alla fine fa un elenco: questa funzione, tante volte, chiesta da questo programma, da questo punto del kernel.

Le ipotesi, scritte prima: il BPF lo carica `sshd` a ogni connessione, e le connessioni le aprono i nostri strumenti di misura (è il «lo strumento fa parte del carico» della regola 12, in grande); la riscrittura del codice la provocano gli strumenti della campagna; la memoria la restituisce un thread del motore stesso. Se reggono tutte e tre, la serie di patch non ha nulla da fare, e una domanda aperta dalla prima pagina del progetto si chiude con un elenco di tre righe.

Nella macchina virtuale lo strumento ha già detto una cosa vera che non cercavo: tra chi fa riscrivere il codice al kernel c'è anche `dawos-tune`, il nostro programma di regolazione, all'avvio. Lì va bene, è prima di tutto. Ma è esattamente il tipo di risposta che serve.

**Com'è andata.** La misura è stata fatta due volte, la sera e la mattina dopo, e le due ore dicono la stessa cosa al ciclo. Lo strumento ha messo un nome accanto a ogni interruzione.

| Che cosa arriva ai core live | Chi lo manda | Perché |
| --- | --- | --- |
| «Dimentica le previsioni dei salti» | `sshd`, a ogni connessione | Installa un filtro di sicurezza, e il kernel per prudenza avvisa tutti i processori |
| «Ho riscritto il mio codice» | `fio`, il carico di disco della campagna | Usa `io_uring`; al primo anello che nasce e all'ultimo che muore il kernel gira un interruttore nel proprio codice |
| «Ho tolto memoria dalla tua mappa» | Il motore stesso | La libreria C restituisce al sistema un pezzo di memoria liberata |

Tre ipotesi, tre conferme sul «chi»; sul «come», una sola l'avevo vista giusta. Che il primo fosse `sshd` lo pensavo da giorni, e con il traffico su una connessione sola il conto è andato da 116 a **zero**. Che il secondo fosse uno strumento della campagna lo pensavo, ma il meccanismo no: non sapevo che aprire il primo anello `io_uring` di una macchina facesse riscrivere al kernel un pezzo di sé. Che il terzo fosse il motore lo pensavo, ma con un'altra chiamata.

Il terzo ha il dettaglio più bello della misura: le tre restituzioni di memoria arrivano **agli stessi secondi nelle due ore**, 531 e 565 e 583 dall'avvio, al millesimo. Non c'entra il carico, non c'entra il caso: è il motore che a quel punto ha chiesto e reso esattamente quella memoria. Un difetto che si ripete uguale è un difetto che si toglie.

E il secondo lascia una regola per il futuro che nessuna lettura mi avrebbe dato: quando la DAW userà `io_uring` per leggere dal disco, dovrà tenere un anello aperto dall'inizio alla fine della sessione. Finché ce n'è uno aperto, l'interruttore non si muove.

Gli strumenti hanno sbagliato due volte, e tutte e due per colpa mia. Il traffico «su una connessione» è passato in un verso solo: 123 GiB in uscita, niente in entrata, per una regola delle shell che credevo di conoscere e che non avevo provato. E la connessione che teneva in vita lo strumento nuovo è caduta dopo un'ora di silenzio: la mattina il rapporto era salvo, la sera prima era andato perso, e l'ho ricostruito dalla traccia. Ora lo strumento finisce il lavoro anche da solo, e scrive prima di parlare.

Quanto alla domanda da cui il passo era partito, se portare nel nostro kernel la serie di patch: quella serie rinvierebbe una sola delle tre interruzioni, e qui quella viene da uno strumento di misura. La decisione è dell'utente.

### P1.9b: togliere alla fonte

_28 novembre: consegnato e misurato._ Con i tre nomi in mano l'utente ha deciso: **la serie di patch non si adotta**. È la seconda volta in tre giorni che una strada lunga, prevista dal primo giorno del progetto, si chiude con una misura: prima il driver audio nostro, ora le patch al kernel. Le due decisioni stanno ognuna nel suo registro (ADR 0026 e 0027), con scritto quando andrebbero riaperte.

Ciò che resta da fare è piccolo e preciso: togliere ogni interruzione là dove nasce.

| Interruzione | Dove nasce | Rimedio |
| --- | --- | --- |
| Memoria restituita | Nel motore | All'avvio il motore dice alla libreria C: la memoria che liberi tienila, non renderla |
| Codice del kernel riscritto | Nel modo in cui la campagna lancia `fio` | La campagna tiene un anello `io_uring` aperto per tutta la sua durata |
| Previsioni dei salti dimenticate | Nelle connessioni SSH dei nostri strumenti | Il traffico su una connessione sola (questa volta nei due versi) |

La previsione che ne viene è la più netta scritta finora: **un'ora sotto carico in cui ai core live non arriva nulla**. Zero. Se qualcosa arriva, lo strumento di P1.9a dice di chi è.

Il primo rimedio è l'unico pezzo di codice «pericoloso» del sottopasso: per parlare con la libreria C serve una chiamata che Rust non sa controllare, e il progetto ha una regola per questo. Quel genere di chiamate sta in un solo modulo, e ognuna ha scritto accanto perché è sicura.

Prima di consegnare ho voluto vedere i due rimedi funzionare, e tutti e due si sono lasciati vedere. Per la memoria, due motori, quello di ieri e quello di oggi, fatti girare senza scheda con lo scambio del grafo, guardando dove finisce il loro mucchio: quello di ieri lo abbassa al secondo 56, quello di oggi mai. Per l'anello, nella macchina virtuale, con lo strumento di P1.9a acceso: senza l'anello ogni lavoro di `fio` fa riscrivere il codice due volte; con l'anello aperto, due lavori di fila e nessuna riscrittura.

Ci sono voluti tre tentativi per il primo confronto. Nella macchina virtuale emulata lo scambio del grafo si ferma subito, è troppo lenta. Con i due motori insieme sul mio PC uno ha fatto 214 scambi e l'altro 34: avrei potuto scrivere «quello nuovo non abbassa il mucchio» ed era vero, ma non aveva nemmeno avuto il tempo di farlo. Un confronto vale se i due lati hanno fatto lo stesso lavoro, e quello va controllato prima di guardare il risultato.

**Com'è andata.** Zero.

| Ingressi non richiesti sui core live, in un'ora sotto carico | Prima | Dopo |
| --- | --- | --- |
| Nel calcolo | 27 | **0** |
| Nell'attesa | 128 | **0** |
| Nella consegna e nel risveglio | 1 | **0** |

Sette milioni e duecentomila cicli, quattro processori, un'ora con il disco, la rete e gli altri venti processori al lavoro, il grafo che cambia ogni secondo: nessuno ha chiesto nulla a un core live. Lo strumento che guarda chi manda ha, tra l'avvio del motore e la sua fine, una pagina bianca.

È il risultato più pulito del progetto finora, e arriva dopo una fila di previsioni sbagliate, cosa che non è un caso. I tre rimedi sono piccoli (una chiamata alla libreria C, un programma che tiene aperta una cosa, una connessione invece di tre) perché prima c'è stata la misura che ha dato un nome a ogni interruzione. Senza quei nomi la risposta sarebbe stata la serie di patch: settimane di lavoro per rinviare una sola delle tre.

Una previsione sbagliata c'è anche qui: il traffico di rete su una connessione è andato a 52 GiB per verso invece dei 60 scritti, la metà di quello a giri. Avevo scritto «ci credo poco», ed era giusto crederci poco.

### P1.9, a conti fatti

Il passo è durato un giorno e mezzo e due sottopassi. Era nel piano come «il kernel»; il kernel non è stato toccato.

- Le interruzioni dei core live avevano **tre cause, tutte fuori dal kernel**: lo strumento di misura, uno strumento della campagna, il nostro programma.
- La serie di patch **non si adotta** (ADR 0027).
- Tolte le cause, **un'ora sotto carico senza un'interruzione**.
- Resta una regola per chi scriverà la DAW: un anello `io_uring` si apre una volta e si tiene.

Con P1.8 e P1.9 il criterio 8 della fase, che chiedeva una risposta scritta sulle due strade lunghe del progetto, il driver audio nostro e le patch al kernel, è raggiunto: **nessuna delle due serve**, ed è scritto perché, con che numeri, e quando ripensarci.

### P1.10a: la prova generale

La campagna è la misura che chiude la fase: 24 ore sulla scheda mentre la macchina lavora, più un'ora a 48 kHz, una a 192 kHz e la prova d'urto della protezione. Finora ogni risultato vale per un'ora. Ventiquattro ore dicono tre cose che un'ora non può dire: ciò che si accumula (la riserva dell'interfaccia sul bus, la memoria che il motore non restituisce più), ciò che è raro (una consegna USB oltre il margine, stimata a una al giorno), e ciò che dipende dall'ora, se c'è.

Prima di partire, tre decisioni prese con l'utente.

- **La forma del buffer è quella misurata**, `192:3`. Il piano della fase, scritto quando il motore non esisteva, diceva «256 campioni»: nessuna misura è stata fatta così, e il giro sarebbe salito al limite del requisito. Un piano scritto prima delle misure si corregge con le misure, e si scrive che lo si è fatto.
- **Le 24 ore sono un giro solo.** Ventiquattro giri da un'ora sarebbero stati più comodi (un guasto costa un'ora, non un giorno), ma ciò che si accumula in ore non si vedrebbe: ed è la prima delle tre cose che si vanno a cercare.
- **Il traffico di rete passa da due connessioni fisse, con una soglia.** Una connessione dà la metà del traffico di prima; i giri di connessioni nuove ne danno il doppio ma interrompono i core live. Due connessioni tenute aperte dovrebbero dare quasi il traffico di prima senza le interruzioni. E la campagna, che finora non guardava quanto traffico c'era stato, ora fallisce sotto i 40 GiB l'ora per verso.

Nel chiedere la terza decisione ho dato due numeri sbagliati: «52 GiB l'ora» per una connessione e «98» per i giri. Erano i **totali di una campagna di 70 minuti**; all'ora sono 44,5 e 84,5. Il rapporto tra i due non cambia e la decisione regge, ma la soglia di 40 era stata proposta credendo di avere un margine di 12 GiB sotto il valore di una connessione sola, e ne aveva 4,5. L'errore è nel capitolo 5, con la regola che ne viene.

**Perché una prova generale.** Un giro di 24 ore che fallisce alla ventesima per un difetto dello strumento costa un giorno. Le due ore a 48 e a 192 kHz sono comunque da fare: si fanno prima, sotto la stessa campagna e con tutti gli strumenti delle 24 ore accesi (la soglia sul traffico, le due connessioni, chi chiama i core live, il bus letto a intervalli, qui ogni quarto d'ora invece che ogni ora). Sono misure dell'accettazione e insieme il collaudo degli strumenti.

Le previsioni, scritte prima: tutte e due le ore passano, senza un'interruzione sui core live; il giro a 48 kHz è uno dei quattro valori già visti con un thread solo; il traffico con due connessioni sta tra 65 e 90 GiB l'ora per verso («ci credo poco»: dipende dal PC); la prova d'urto dà cinque casi su cinque.

**L'esito.** Undici previsioni su dodici hanno retto.

| | 48 kHz | 192 kHz |
| --- | --- | --- |
| Verdetto | `PASS`, zero xrun | `PASS`, zero xrun |
| Giro | 369 campioni, 7,69 ms | 1449 campioni, 7,55 ms |
| Risveglio peggiore | 14,89 µs | 15,53 µs |
| Margine minimo | 788 µs | 784 µs |
| Interruzioni non richieste | zero | zero |
| Uscita presso il controller, cinque letture | 1115–1120 µs | 1100 µs, sempre |

La prova d'urto: cinque casi su cinque. La campagna: `PASS`.

Quella sbagliata è il traffico di rete: avevo scritto tra 65 e 90 GiB l'ora, e sono stati 109 e 111. Due connessioni hanno dato due volte e mezza il traffico di una, non «quasi il doppio». Non so perché, e l'ho scritto come ipotesi, non come spiegazione. È un errore dal lato comodo, ma è un errore: di come il PC divide il lavoro tra le connessioni sapevo meno di quanto la forbice lasciava credere.

Lo strumento che guarda chi chiama i core live ha mostrato, per la prima volta per intero, **che cosa succede quando un motore finisce**: i thread restituiscono la memoria, la traccia si spegne e il kernel riscrive il proprio codice, e mezzo secondo dopo arriva una chiamata di un tipo mai visto, di un thread del kernel che aspetta che nessuno stia più leggendo la traccia. Tutto dopo l'ultimo ciclo: lo spegnimento è rumoroso quanto l'avvio, e come l'avvio sta fuori dalla musica.

### P1.10b: le 24 ore

Nessun file nuovo: gli strumenti sono quelli della prova generale, e la macchina non cambia immagine. Cambia la durata, e con la durata ciò che si può chiedere a chi esegue: il PC che resta sveglio un giorno intero, perché il traffico di rete parte da lì; nessun comando verso la macchina per 24 ore, perché ogni connessione è un'interruzione; e se qualcosa si rompe a metà, i dati si copiano prima di ripartire.

Le previsioni dicono dove credo poco. Che il giro passi, abbastanza. Che in 24 ore non salti nemmeno un microframe sul bus, poco: la stima di P1.8e era uno al giorno. Che in 172 milioni di cicli non compaia un'interruzione di un tipo nuovo, poco: un'ora ne ha 7 milioni. Sono le due cose che questa misura esiste per vedere, e scrivere «zero, ma ci credo poco» è il modo onesto di dire che la previsione è una scommessa.

Ho riletto i contatori del motore per un giro 24 volte più lungo (sono a 64 bit, e le liste hanno un tetto). È una lettura, non una prova: un giro di 24 ore si prova solo facendolo.

**Due partenze a vuoto.** Le 24 ore sono ripartite due volte perché la rete di casa è caduta. La macchina continuava a misurare; lo strumento che manda il traffico dal PC, alla prima connessione rotta, usciva. L'avevo scritto per un'ora, e in un'ora la rete non cade. Avevo riletto i contatori del motore per le 24 ore, e non gli strumenti intorno: l'errore è lì. Ora lo strumento riapre le connessioni, dice quando sono mancate e per quanto. Il prezzo è scritto: ogni connessione riaperta interrompe una volta i core live, e il rapporto delle 24 ore avrà quelle interruzioni con il loro nome. Una misura di un giorno su una rete di casa non è una misura senza incidenti: è una misura in cui gli incidenti sono contati.

**L'esito.** Al terzo tentativo, 24 ore intere.

| | 24 ore a 96 kHz |
| --- | --- |
| Verdetto | `PASS` |
| Xrun | zero |
| Campioni del conteggio | 8,3 miliardi al loro posto, nessuno fuori |
| Giro | 728 campioni, 7,58 ms, all'inizio e alla fine |
| Risveglio peggiore | 18,68 µs; nessun ciclo sopra i 20 su 172,8 milioni |
| Margine minimo | 781,53 µs |
| Chiamate di sistema nel calcolo | zero |
| Microframe saltati sul bus | zero, in 23 letture orarie |

Delle due scommesse, una è andata bene e una no. Sul bus non è saltato nulla: la stima «uno al giorno» era pessimista. Di interruzioni invece ce ne sono state: 32 nel calcolo, in otto momenti. Cinque sono le connessioni SSH fatte per riprendere il traffico dopo la caduta della rete, e si sapeva. **Tre sono di un tipo nuovo, ed è il kernel per conto suo.**

Il kernel, quando libera una zona della propria memoria virtuale, non la restituisce subito: la mette da parte, e quando ne ha messe da parte abbastanza le restituisce tutte insieme, e in quel momento chiede a ogni processore di dimenticare quegli indirizzi. Sotto il carico della campagna succede ogni tre ore e mezza: sei volte in un giorno, zero o una in un'ora. Per questo in sette ore diverse di misura non si era mai visto. Costa due microsecondi su un margine di 781.

È la ragione per cui si fa una misura di 24 ore, vista dal vero: **ciò che succede sei volte al giorno, in un'ora non esiste.** E dice qualcosa sull'ADR 0027, che aveva chiuso la questione delle patch al kernel scrivendo anche quando riaprirla: «se restano ingressi che vengono dal kernel in sé, e pesano». Ne restano. Non pesano. La decisione regge, ma regge sulla seconda metà della frase, e l'ADR ora lo dice.

Altre due previsioni sbagliate, piccole: i cicli «cominciati in ritardo» sono stati 756 e non 900–1200, il traffico 93–95 GiB l'ora e non 100–115. In tutto, in P1.10b, nove previsioni rette su tredici; delle quattro smentite, due le avevo scritte con «ci credo poco».

### P1.10, a conti fatti

- **I criteri 2, 3, 4, 5 e 6 della fase sono raggiunti**, a 48, 96 e 192 kHz.
- **In 24 ore nulla si accumula**: né il giro, né il tempo dell'uscita sul bus, né il ritardo dei risvegli.
- **La patch `iso_asap` è confermata** (ADR 0026): un giorno intero senza uno slittamento.
- **Un punto aperto in più** (A-78): la pulizia della memoria del kernel, sei volte al giorno.
- **Tre partenze per un giro**: la parte meno affidabile della misura era la rete di casa, e lo strumento che non la sopportava.

La Fase 1 ha ora tutti i suoi criteri misurati, dall'1 all'8. Resta il nono: scriverlo.

### P1.11: la chiusura, e la Fase 1 a conti fatti

L'ultimo passo non misura nulla: scrive. Il [rapporto della fase](../misure/fase-1/rapporto.md) dice in un posto solo che cosa è vero alla fine, per chi non ha letto le guide dei passi.

La domanda della fase era una: **la piattaforma della Fase 0 regge un motore audio vero?** La risposta, con i numeri:

| | |
| --- | --- |
| 24 ore sulla scheda, sotto carico | nessun xrun, nessun campione fuori posto su 8,3 miliardi |
| Latenza di andata e ritorno, per il cavo | da 7,8 a 9,1 ms secondo la frequenza; il limite è 10 |
| Risveglio peggiore | 18,7 µs; il limite è 50, l'obiettivo 20 |
| Margine minimo del calcolo, al 60 % di carico | 781 µs su 2000 |
| Chiamate di sistema nel calcolo | zero, e il motore le ferma se capitano |
| Il grafo su quattro processori | 3,56 volte più svelto che su uno |

Tre cose la fase le ha trovate senza cercarle, e valgono più dei numeri.

- **Le strade lunghe non servivano.** Il progetto aveva messo in conto un driver audio proprio e una serie di patch al kernel. Tutte e due le domande sono state chiuse con «no», e non per stanchezza: ogni volta la misura ha mostrato che il problema stava altrove (nel controller USB; nei nostri strumenti e nel nostro programma), e che il rimedio era di una riga.
- **Lo strumento di misura è parte della macchina.** Una connessione, una traccia, un programma di carico che apre e chiude una cosa: ognuno arrivava ai processori riservati. Metà del lavoro sul «kernel» è stato togliere il disturbo che facevamo noi.
- **Le previsioni sbagliate hanno fatto strada quanto quelle giuste.** Il capitolo 5 ne conta decine. Quasi ogni scoperta della fase è cominciata da un numero scritto prima e smentito dopo.

Che cosa la fase non dice è scritto nel rapporto, sezione 10: una macchina sola, un'interfaccia sola, un giorno solo, un carico finto. La Fase 2 comincia da lì.

### Dopo la chiusura: il rapporto riletto contro il prompt

Avevo scritto, consegnando il rapporto, che non potevo verificare se copriva tutto ciò che il prompt della fase chiedeva: il prompt non è nel repository. L'utente ha risposto con un elenco da spuntare. Ne sono uscite quattro cose.

- **La numerazione dei criteri era sbagliata.** Dal 2 al 6 li avevo ricostruiti dal piano, e il mio «criterio 3» era il margine, mentre nel prompt è l'ora a 48 e a 192 kHz. I numeri misurati erano giusti; le etichette no. Un rapporto che cita «il criterio 3» e intende un'altra cosa è un rapporto che qualcuno, tra un anno, leggerà male.
- **Mancava un posto solo per gli scostamenti**: otto volte la fase ha fatto qualcosa di diverso da ciò che il prompt diceva, ognuna con la sua decisione. Erano tutte scritte, sparse in otto guide. La più istruttiva è la quarta: il prompt chiedeva una «configurazione» del driver di serie, e ciò che è stato adottato è una patch del kernel. Piccola, giustificata, decisa insieme: ma non è una configurazione, e va chiamata con il suo nome.
- **Due frequenze non sono mai state misurate** (88,2 e 176,4 kHz). Il passo P1.5 le aveva rimandate alla campagna; la campagna ha misurato le altre tre; nessuno se n'è accorto, io per primo.
- **Due registri dei rischi numerano in modo diverso**: quello del repository e quello del documento di progetto chiamano K-16 due cose diverse.

Nessuna delle quattro cambia l'esito della fase. Tutte e quattro dicono la stessa cosa: **chi scrive il rapporto non è la persona giusta per dire che è completo**. La frase «non ho verificato che…» in fondo alla consegna è servita: è da lì che è partito l'elenco.

### Fase 2: l'apertura

La Fase 2 si chiama «sessione e progetto». Alla fine dawOS deve aprire un brano, suonarlo dal disco, registrarci sopra, salvarlo continuamente e ritrovarlo intatto dopo un crash. La domanda è una sola: la sessione di riferimento (256 tracce, otto nodi di carico l'una, sedici dal vivo) regge sul 285K con il disco vero?

La prima consegna non ha codice. Ha tre documenti.

- **Il piano**: dieci passi, dieci rischi nuovi, e una tabella di ciò che il prompt dà per scontato e che non è vero. Due esempi. Il carico della campagna, com'è oggi, occupa proprio i processori su cui andrà il calcolo anticipativo: senza decidere che cosa farne, il criterio «non oltre il 75 %» non si può misurare. E un file di registrazione che superi i 4 GiB in due ore, come il criterio chiede, a 96 kHz esiste solo se la traccia è stereo.
- **Le domande**: le cinque rimaste dalla Fase 1 e sette nuove. Quella che pesa di più viene da una misura della Fase 1: un processo che restituisce memoria fa pulire la memoria di traduzione a tutti i processori su cui girano i suoi thread. Quindi chi parla con il disco non può stare nello stesso processo dei thread live, o deve vivere con le loro regole. Propongo un processo a parte.
- **Il progetto, in bozza**: quattro processi e tre confini. È scritto sulle risposte che raccomando, e dice a ogni sezione da quale domanda dipende.

Perché una bozza e non il progetto finito, come il prompt chiedeva: il formato del journal dipende da quattro domande, la forma dei processi da due. Scriverlo finito prima delle risposte voleva dire scegliere al posto dell'utente, o riscriverlo.

### P2.0a: il raccordo, prima parte

L'utente ha scelto tutte le alternative raccomandate. Il primo passo della fase non scrive la sessione: **legge la macchina**.

Il piano della Fase 2 ha una decina di frasi marcate «da verificare»: quale scheduler ha il disco, quanto costa la cifratura sui processori che la faranno, come la scheda porta il MIDI, dove finiscono le tastiere. Sono tutte letture di pochi secondi. Farle dopo aver scritto il codice vorrebbe dire scoprire tardi ciò che si poteva sapere subito: è l'errore della Fase 0 con i menu del firmware «descritti a memoria».

Una parte delle letture non ha avuto bisogno della macchina vera. Il kernel della macchina virtuale è lo stesso del 285K, quindi ciò che dipende solo da lui lo si legge qui. Tre cose sono uscite prima ancora di chiedere un comando all'utente: le priorità di lettura e scrittura, oggi, non le guarda nessuno (il disco non ha uno scheduler in uso, ma due sono disponibili); per il MIDI il kernel andrà ricostruito con due opzioni in più; e la memoria che il kernel «pulisce» sei volte al giorno (la scoperta delle 24 ore) è fatta quasi tutta di pile di thread.

Nello stesso sottopasso, le due frequenze che la Fase 1 aveva dimenticato: 88,2 e 176,4 kHz, cento avvii e dieci minuti l'una, con gli strumenti di allora.

**Il primo tentativo.** Le letture sono andate. La calibrazione è finita in dieci secondi con zero su due, senza aver misurato nulla. Con la tastiera MIDI collegata, come il passo chiedeva, le schede audio USB erano due: per il kernel una tastiera MIDI è una scheda audio senza audio, e ha preso il numero zero. Gli strumenti cercavano «la prima scheda USB». L'hanno trovata.

È un difetto da niente, e dice una cosa seria sul passaggio dalla Fase 1 alla Fase 2: per undici giorni la macchina ha avuto una sola cosa collegata, e ogni strumento lo dava per scontato senza saperlo. Il raccordo serve a questo. La prima tastiera collegata ha rotto tredici strumenti; meglio lei, oggi, che il motore tra un mese.

Dalle letture, tre notizie. La cifratura costa poco: un processore del dominio di sistema cifra 5,8 GB al secondo, e la sessione ne chiede 0,2. Il MIDI della scheda viaggia veloce (un pacchetto ogni 125 µs), quello della tastiera piano (uno al millisecondo). E tutto, scheda, tastiera musicale, tastiera del PC e schermo, sta su un controller USB solo, come si temeva.

**Il secondo tentativo.** Le due frequenze passano: 8,5 ms a 88,2 kHz e 8,2 a 176,4, cento avvii l'una; dieci minuti senza un xrun. Il criterio 10 è il primo della fase a chiudersi, e non ha chiesto una riga di codice del motore.

Ma un avvio su cento, a 176,4 kHz, è partito con il buffer d'uscita pieno: è l'«avvio corto» della Fase 1, quello a cui il passo P1.8g aveva dato un rimedio, provato provocando il caso. Qui il rimedio ha fatto metà del lavoro: ha ceduto il primo periodo, e poi ha restituito 31 campioni di silenzio su 384. Il giro di quell'avvio è finito un millisecondo più corto, con dieci scritture corte all'inizio.

La ragione per cui non si era visto è semplice e un po' imbarazzante: il rimedio era stato provato a quattro frequenze, tutte con un periodo di 2 ms esatti. A 88,2 e 176,4 kHz il periodo dura 2,18 ms e non va a tempo con il millisecondo del bus. Sono proprio le due frequenze che la Fase 1 aveva dimenticato di misurare. **Un rimedio provato dove il caso è comodo non è provato dove il caso è scomodo**, e il caso scomodo era quello non misurato.

Non blocca nulla oggi. Peserà quando il motore sarà un servizio che avvia i flussi una volta sola: lì un avvio storto dura quanto la sessione. È un punto aperto, con una prova di cinque minuti per capire se succede sempre.

**La prova di cinque minuti, e un'ipotesi che cade.** Avevo una spiegazione pronta per l'avvio corto: a queste frequenze il periodo non va a tempo con il millisecondo del bus. Era plausibile, aveva un meccanismo, e l'avevo scritta con «ci credo abbastanza». Venti avvii provocati per frequenza: il rimedio regge quaranta volte su quaranta. La spiegazione è sbagliata.

Il dato giusto era nella stessa riga che avevo letto: nell'avvio storto l'uscita aveva da suonare 1152 campioni, il buffer intero, contro i 623 soliti. Non aveva ancora cominciato a suonare. Lo strumento che «provoca il caso» fa credere al motore che il buffer sia pieno, ma il buffer non lo è: prova il rimedio contro un caso finto. In P1.8g avevo scritto la regola 17, «una misura deve poter fallire», e l'avevo rispettata: su un caso che avevo costruito io.

Due cose da tenere. Una spiegazione con un meccanismo convincente vale quanto una senza, finché non c'è la prova che la può smentire: qui la prova costava cinque minuti. E un caso raro simulato non è il caso raro: il rimedio vero, per un servizio che avvia i flussi una volta sola, è forse il più semplice, accorgersi dell'avvio storto e rifarlo.

### P2.0b: la home cifrata

I progetti staranno in una «home» cifrata: un file grande su un disco, che il sistema apre come se fosse un disco a sua volta, cifrato, con dentro un file system. Ogni lettura attraversa tre strati prima di arrivare al disco vero. La Fase 0 li aveva misurati con uno strumento generico; ora si misurano con il carico della sessione di riferimento: 256 file letti insieme, 197 MB al secondo, e sedici scritti con una sincronizzazione dopo ogni blocco.

Tre casi. Il carico da solo. Il carico con accanto un lettore ingordo, che è ciò che farà la cache anticipativa quando ha fretta. E lo stesso con uno «scheduler», il pezzo del kernel che decide in che ordine servire le richieste e che sa leggere le priorità: oggi sul disco non ce n'è nessuno, quindi le priorità che il progetto prevede non le guarda nessuno.

La home è di prova in un senso preciso: la chiave sta in chiaro accanto ai dati. Non protegge nulla, e non deve: serve a misurare quanto costa la cifratura, non a nascondere qualcosa.

**Il primo giro.** La home regge: 197 MB al secondo letti da 256 file, la lettura più lenta a 15 millesimi di secondo, i processori del disco occupati per meno del 2 %, quelli dell'audio mai toccati. Dieci previsioni, nove rette.

E il risultato del giro sta fuori dalle previsioni. Avevo scritto che cosa mi aspettavo dalle **letture** con un lettore ingordo accanto, perché è delle letture che vive la riproduzione. Le letture hanno retto. Le **scritture** no: con il lettore ingordo, una scrittura su dieci ha impiegato più di un decimo di secondo, e la peggiore quasi un secondo. Sono le scritture della registrazione e del journal. Con uno scheduler sul disco sono tornate normali.

La tabella delle previsioni è onesta su ciò che contiene e muta su ciò che manca: **una previsione giusta sulla domanda sbagliata**. La misura l'ha mostrato lo stesso, perché lo strumento stampava i tempi di tutti i lavori e non solo di quello su cui avevo scommesso (regola 11: ciò che una prova non giudica, lo deve almeno mostrare).

Non so ancora perché le scritture si fermano e le letture no, né quale parte dello scheduler le protegge. Invece di scegliere una spiegazione, come la mattina con l'avvio corto, questa volta ho aggiunto quattro casi che le separano.

**Il secondo giro.** Quattro previsioni, una retta. Le due idee che avevo in testa erano sbagliate tutte e due. Pensavo che la contesa fosse al disco: è allo strato di mezzo, il dispositivo che fa sembrare disco un file. Pensavo che lo scheduler proteggesse le scritture per conto suo: senza le classi di priorità le affama, fino a tredici secondi di attesa. E c'è di peggio: anche nella configurazione buona, ogni tanto una sincronizzazione su disco aspetta sei secondi, perché lo scheduler serve prima tutto ciò che è «urgente» e il lavoro che il file system fa per conto di una sincronizzazione non porta l'etichetta di chi l'ha chiesta.

Messe in fila, le sei configurazioni dicono una cosa che nessuna da sola diceva: **con un lettore ingordo non c'è un'impostazione del kernel che vada bene.** Senza scheduler le scritture aspettano un secondo; con lo scheduler aspettano poco, ma una sincronizzazione può aspettarne sei.

Il progetto della fase affidava la convivenza tra riproduzione e cache alle priorità del kernel. La via d'uscita è più semplice, ed è una conseguenza di una decisione presa per un'altra ragione: tutto il disco della DAW passa da un processo solo. Quel processo sa che cosa è urgente; può, semplicemente, non essere ingordo. Il terzo giro prova questo: lo stesso lettore, che si trattiene.

Su questo disco oggi ho sbagliato tre previsioni su quattro. Le prossime le ho scritte con «ci credo poco», e non per modestia.

**Il terzo giro.** Avevo due modi di «trattenersi» e pensavo che il primo fosse il migliore: tenere poche richieste in volo. Sbagliato di nuovo: il disco è così svelto che due richieste alla volta lo tengono quasi al massimo, e le scritture aspettano lo stesso un secondo. Il secondo modo, un tetto alla quantità (400 MB al secondo), le lascia come a disco tranquillo.

**Conta quanto si legge, non quante richieste si fanno.** Quando le letture portano il disco al suo limite, le scritture aspettano; sotto il limite, no.

Tre giri, diciannove previsioni, sei sbagliate: tutte quelle sulle letture hanno retto, quasi nessuna di quelle sulle scritture. Non è sfortuna: è la misura di quanto so di questo disco sotto quei tre strati. Il conto va tenuto, perché tra qualche settimana c'è la registrazione, che è fatta di scritture.

Il metodo ha funzionato meglio delle previsioni. Tre giri da venti minuti, ognuno pensato per smentire l'idea del giro prima, hanno portato a una regola di progetto semplice: **il processo del disco non è mai ingordo**. Si poteva arrivarci ragionando? Forse. Ma ragionando ero arrivato, la mattina, a tre spiegazioni sbagliate.

### P2.0c: la tastiera, e quattro ore di niente

Due misure brevi da preparare e lunghe da aspettare. La prima: suonare la tastiera mentre il motore gira, perché tastiera e scheda audio stanno sullo stesso controller USB, e nessuno ha mai guardato se una disturba l'altra. La seconda: lasciare il motore acceso quattro ore senza nient'altro, e contare quante volte il kernel fa la sua pulizia di memoria quando la macchina non lavora.

**La tastiera.** Suonata per dieci minuti con il motore acceso: nessuna differenza che si possa misurare. Stesso giro, stesso ritardo dei risvegli, stesso tempo sul bus, al microsecondo. È una buona notizia con un limite scritto: era una tastiera, suonata da una persona, cinquemila byte in dieci minuti. Una superficie piena di cursori ne manda mille volte tanti.

Ci sono voluti quattro tentativi per fare due giri, e la colpa è di un comando: per tenere aperta la porta della tastiera avevo usato `timeout`, un programma che c'è in ogni sistema Linux tranne, a quanto pare, nel nostro. Non l'avevo provato, perché qui non c'è una tastiera; ma che il comando esistesse nell'immagine lo potevo controllare in un minuto nella macchina virtuale. È la regola 13 («ogni comando che uno strumento usa deve esistere nell'immagine»), che vale anche per i comandi scritti a mano in una guida.

**Quattro ore di niente.** Il motore acceso per quattro ore, senza carico: ventotto milioni di cicli, nessuna interruzione, nessuna pulizia della memoria del kernel. È il risultato sperato, e va letto con prudenza: sotto la campagna le pulizie erano una ogni tre ore e mezza, quindi in quattro ore se ne aspettava una. Non vederla capita una volta su tre anche se nulla è cambiato. «Zero» qui vuol dire «compatibile con la buona notizia», non «dimostrata». La regola 21 l'avevo scritta dieci giorni fa; applicarla a un risultato che mi piace è un'altra cosa.

### P2.0, a conti fatti

Il raccordo doveva essere una formalità: qualche lettura e due frequenze dimenticate. È durato due giorni e ha cambiato tre cose del progetto prima che esistesse una riga di codice.

- **La scheda non si sceglie per posizione.** La prima tastiera collegata ha rotto tredici strumenti.
- **L'avvio dei flussi va rifatto quando viene storto**, invece di curarlo: il rimedio della Fase 1 era provato contro un caso finto.
- **Il disco si protegge da sé.** Le priorità del kernel, su cui il progetto contava, o non le legge nessuno o portano uno stallo peggiore del male. Il processo del disco tiene un tetto alla propria ingordigia.

Quarantadue previsioni scritte prima, trentadue rette. Le dieci sbagliate stanno quasi tutte in due posti: le scritture su disco e le spiegazioni date in fretta. Sono i due posti da cui la Fase 2 deve passare.

### P2.1: il progetto, e cinque decisioni scritte

Nessun codice e nessuna misura: il progetto della fase smette di essere una bozza, e le decisioni prese in questi giorni diventano cinque registri (gli «ADR»), uno per argomento: i processi, il journal, il tempo, l'annullamento, la campagna.

Un ADR non è il verbale di una scelta. Ha quattro parti che contano più della decisione: il **contesto** (che cosa si sapeva), le **alternative scartate** (e perché), le **conseguenze** (che cosa costa), e **quando si riapre**. L'ultima è quella che manca quasi sempre nei progetti: scrivere oggi a quali condizioni la decisione va ripensata, perché chi la ritroverà tra un anno non sappia solo che cosa si è deciso, ma che cosa l'avrebbe fatta cambiare.

Tre di queste decisioni vengono dritte dal raccordo, cioè da misure fatte prima di scrivere una riga di codice: il disco in un processo suo, il tetto alle letture non urgenti, la scheda nominata per identità. Una viene da una lettura del sorgente fatta al momento giusto: per decidere come il «piano» passa dalla sessione al motore temevo di dover scegliere tra una strada facile e sbagliata e una giusta e lunghissima. Guardando com'è fatta la struttura che il compilatore produce già, c'era una terza strada: è fatta solo di numeri, può viaggiare così com'è.

### P2.2a: i mattoni, prima della casa

Il primo codice della fase non sa che cos'è un progetto. È un crate di cinque moduli (`dawos-codec`): come si chiama una cosa, come ci si accorge che un record è rovinato, come si scrive ciò che deve durare anni.

**Un identificativo che porta l'ora.** Ogni traccia, clip, file e comando ha un numero di 128 bit, un UUID «versione 7»:

| Bit | Che cosa |
| --- | --- |
| 48 | I millisecondi dal 1970 |
| 4 | Il numero 7: «sono di questo tipo» |
| 12 | Un contatore: distingue e ordina ciò che nasce nello stesso millisecondo |
| 2 | La famiglia degli UUID |
| 62 | Caso, chiesto al kernel |

Poiché comincia con il tempo, ordinare gli identificativi è ordinare per nascita. In testo ha davanti che cosa nomina: `trk_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0f` è una traccia, e chi lo passa dove serve una clip viene fermato subito, non tre funzioni dopo.

**Due modi di accorgersi che qualcosa non torna.** Il CRC è un conto di 32 bit sui byte di un record: se la corrente è mancata a metà scrittura, non torna. L'impronta (BLAKE3) lega ogni record a quello prima: serve a riconoscere, in un file che si riusa, dove finiscono i record nuovi e cominciano i resti di quelli vecchi, che presi uno per uno sono record perfetti.

**Un formato che si possa allargare.** Il journal è scritto in CBOR, che è JSON in binario. La scelta che conta non è CBOR, è la regola: ogni campo ha un **numero**, e quel numero è suo per sempre. Chi legge prende i numeri che conosce e salta gli altri. Un programma di oggi legge un progetto di domani (ignora ciò che non sa) e uno di domani legge un progetto di oggi (ciò che manca ha il valore che aveva quando non esisteva). La prova che lo verifica scrive con una «versione 3» e legge con una «versione 1», poi il contrario, poi controlla che i byte riscritti siano identici.

E una prova di un altro genere: prendere un record buono, troncarlo a ogni lunghezza, cambiare ogni byte in ogni altro valore, e chiedere al lettore una cosa sola, **non cadere**. Più di diecimila record sbagliati, e ognuno deve dare un errore o un valore, mai un arresto. Chi legge un file dal disco legge ciò che c'è, non ciò che ha scritto.

**Una dipendenza non viene da sola.** Delle due librerie approvate, quella accanto a cui avevo scritto «da verificare che non porti altro» non porta nulla. L'altra, accanto a cui non avevo scritto niente, ne porta quattro. Il dubbio scritto è stato controllato; quello non scritto è arrivato come sorpresa (è la regola 16, un'altra volta).

### P2.2b: il progetto in memoria, e il tempo

Il secondo crate della fase (`dawos-model`) dice che cos'è un progetto: tracce, bus, clip, file, curve, e il tempo che li tiene insieme.

**Due orologi e una frazione.** Il motore conta campioni; il musicista conta battute. A 120 quarti al minuto e 48 kHz un tick (un quindicimillesimo di quarto, più o meno) dura 1,5625 campioni: quasi nessun tick cade all'inizio di un campione. Se a ogni cambio di tempo si ripartisse dal campione arrotondato, ogni cambio perderebbe una frazione, e dopo mille cambi l'errore si sentirebbe. La mappa del tempo tiene invece, per ogni cambio, il posto **esatto**: tot campioni interi più una frazione, scritta come numeratore intero. I conti restano tra interi (a 128 bit), e l'arrotondamento si fa una volta sola, alla fine.

**Una prova che trova un difetto di progetto.** L'ADR diceva: arrotondare verso il basso. Per andare da tick a campioni è giusto. Per tornare, scrivendo la prova dell'andata e ritorno è venuto fuori che arrotondando in basso anche lì ogni giro perde un tick: tick 1 → campione 1 → tick 0 → campione 0. Una traccia portata da «musicale» ad «assoluta» e indietro si sarebbe spostata, poco, ogni volta. La definizione giusta dell'inversa è un'altra, «il primo tick che non cade prima del campione», e con quella il giro torna dove era partito. Il codice che avevo scritto faceva esattamente ciò che l'ADR chiedeva; era l'ADR a non aver pensato al ritorno.

**Un progetto che non si modifica.** Un progetto, qui, è un valore: non lo si cambia, se ne fa uno nuovo. Sembra uno spreco, e lo sarebbe se il nuovo copiasse tutto. Ma tracce, bus e file sono tenuti con puntatori condivisi: il progetto nuovo punta alle stesse 255 tracce del vecchio e a una copia di quella cambiata. Costa 8 microsecondi. In cambio il progetto di prima è ancora lì, intero: annullare è tornare a tenerlo in mano, e una transazione abbandonata è un progetto nuovo che nessuno guarda più.

**Sette previsioni sui costi, due giuste.** Tutte sbagliate di meno di quattro volte, quasi tutte per difetto. Quelle giuste erano i conti semplici (una divisione, una copia); quelle sbagliate avevano dentro l'allocatore di memoria e la cache del processore, che non avevo stimato. Due dei numeri veri cambiano il lavoro dei passi dopo: controllare un progetto grande per intero costa 6 ms, troppo per farlo a ogni comando; scriverlo in byte ne costa 25.

Sul PC di sviluppo le quattro previsioni hanno retto: stesse prove, stesse dimensioni al byte, e tempi circa la metà di quelli misurati dove il codice è stato scritto.

### P2.2c: il journal su disco

Il terzo crate (`dawos-journal`) è il primo che tocca il disco. Non sa che cosa sia un comando: gli si danno dei byte da ricordare, e lui garantisce una cosa sola, che dopo una caduta si ritrovi tutto ciò che era stato messo al sicuro e niente di inventato.

**Scrivere in fondo, e sapere dove si è arrivati.** Un journal è un file a cui si aggiunge soltanto. Il problema non è scrivere, è rileggere dopo una caduta: dove finisce ciò che è buono? Ogni record porta tre cose per rispondere. La **lunghezza**, che se è assurda dice che lì non c'è un record. Il **CRC**, che non torna se il record è stato scritto a metà. L'**impronta** che lo lega al record prima, che non torna se quel record è di un'altra storia: un file riusato è pieno di record vecchi perfetti, ognuno con il suo CRC giusto. La lettura si ferma al primo che non passa, e dice per quale dei tre motivi.

**Il file nasce già pieno.** Un file che cresce costringe il file system, a ogni sincronizzazione, a mettere al sicuro anche la propria contabilità (dove sta il file, quanto è lungo): nel raccordo era il doppio del tempo. Perciò un segmento nasce di 64 MiB di zeri **scritti**, e i record ci vanno sopra. Scriverli costa (decine di millisecondi), e si fa prima, su un file di scorta: quando serve un segmento nuovo, è una rinomina.

**Un punto di ripristino è una sequenza, e l'ordine è tutto.** Ogni tanto il progetto intero va in un file, perché aprire non voglia dire rileggere centomila comandi. Sono cinque scritture su file diversi, e la corrente può mancare tra due qualunque. L'ordine è scelto perché a ogni istante ci sia **un** modo valido di aprire: prima il file del progetto, poi il segmento vecchio al sicuro, poi il segmento nuovo che nomina quel file con la sua impronta, e solo allora si taglia il vecchio e si aggiorna il manifest. Una prova interrompe dopo ognuno dei cinque passi e riapre.

**Tre scelte che la decisione scritta non conteneva.** L'ADR diceva che cosa il journal deve garantire; scrivendo il codice sono servite tre cose in più (ogni segmento comincia con un punto di ripristino; un segmento chiuso viene tagliato; l'impronta copre anche tipo e revisione). Sono scritte nell'ADR con la loro data e segnate «da confermare»: una decisione presa da chi scrive il codice, mentre lo scrive, è la più facile da non vedere più.

**Cancellare ciò che non si capisce.** La prima stesura dell'apertura, trovato un segmento illeggibile dopo quello buono, lo cancellava. Funzionava in tutte le prove. Ma quel ramo scatta proprio quando qualcosa è andato in un modo che non avevo previsto, cioè quando ho meno ragione di fidarmi del mio giudizio su che cosa sia «illeggibile». Ora lo sposta in una cartella e lo conta.

**Misurato prima di prevedere.** Il programma di misura l'ho lanciato appena compilava, per vedere se andava; e i numeri erano sullo schermo prima che avessi scritto che cosa mi aspettavo. Dopo, una previsione non si può più scrivere onestamente. Non ne è venuto un danno (su questa macchina il disco è finto, e i numeri non decidono nulla), ma è la regola 1, e la tentazione viene proprio dagli strumenti nuovi.

**Ciò che le prove non dicono.** Le prove imitano una caduta tagliando i file a programma fermo. Verificano la logica del recupero, non che il disco faccia ciò che promette quando la corrente manca davvero. Quella prova si fa sul 285K, staccando la spina.

Sul PC di sviluppo, sette previsioni su otto. Quella smentita: scrivere 64 MiB di zeri lì costa mezzo secondo, dieci volte più che dove il codice è nato. E una sincronizzazione 0,17 ms: nemmeno quel disco è un disco vero. Le tre scelte di formato sono state confermate.

### P2.2d: i comandi, e come si ricorda che cosa hanno fatto

Il quarto crate (`dawos-command`) sta tra un comando che arriva e i byte che vanno nel journal: 45 comandi, le transazioni, l'annullamento.

**Che cosa si scrive quando qualcosa cambia.** Ci sono due modi di ricordare un cambiamento. Scrivere il **comando** («rinomina la traccia 3 in Voce») è compatto, ma per riaprire il progetto bisogna rieseguirlo, e tra un anno il programma che lo riesegue non sarà quello che l'ha eseguito. Scrivere la **modifica** («il nome della traccia 3 era Traccia 3, ora è Voce») non dipende da nessun programma: chi riapre non deve sapere che cosa fa un comando, solo mettere il valore nuovo al posto del vecchio. Il journal scrive tutti e due: il comando per dire chi ha fatto che cosa, la modifica per riaprire. E la modifica, avendo dentro anche il valore vecchio, è già il suo contrario: annullare è scambiare i due lati.

**Chi scrive la modifica.** Il modo ovvio è che ogni comando annoti ciò che tocca. Sono 39 comandi, e ognuno può dimenticare qualcosa: togliere un bus cambia anche tutte le tracce che gli mandavano il suono. Un'annotazione dimenticata non si vede subito: si vede il giorno in cui il progetto, riaperto, è diverso. Qui nessun comando annota nulla. Un comando cambia una copia del progetto; poi una funzione sola confronta la copia con l'originale e scrive le differenze. Confrontare due progetti sembra caro, e lo sarebbe, se non fosse per la scelta di P2.2b: ciò che un comando non ha toccato è, nelle due copie, **lo stesso pezzo di memoria**, e si riconosce guardando l'indirizzo, senza leggerlo. Una scelta fatta per l'annullamento ha pagato una seconda volta dove non era stata pensata.

**Una tabella al posto di quarantacinque tipi.** Ogni comando è una riga di una tabella: nome, argomenti, e per ognuno numero, tipo, limiti. Da quella riga vengono il controllo di ciò che arriva, la forma in JSON, la forma nel journal e il documento. Una prova confronta il documento con la tabella. La descrizione di un comando sta in un posto solo, e ciò che sta in un posto solo non può contraddirsi.

**Tre controlli, tre responsabili.** Gli argomenti li giudica la tabella, prima. Che la traccia nominata esista lo giudica il comando. Che il progetto dopo sia uno che può esistere lo giudica il modello, sugli stessi controlli dell'apertura ma solo su ciò che è cambiato. L'ultimo è una rete: un comando scritto male non può lasciare un progetto sbagliato, viene rifiutato.

**Quattromila comandi a caso.** La prova principale non conosce i comandi: ne tira a caso quattromila, di ogni genere, molti impossibili, e dopo ognuno chiede sempre le stesse cose. Il progetto può esistere? Il record da solo porta dal prima al dopo, al byte? Rovesciato, riporta indietro? Un rifiuto ha lasciato tutto com'era? Alla fine riapplica tutti i record da capo e pretende lo stesso progetto, e annulla tutto e pretende quello di partenza. È una prova che non sa che cosa dovrebbe succedere, solo che cosa deve restare vero: per questo trova gli errori a cui nessuno aveva pensato.

**Una prova che non poteva fallire, trovata rompendo il codice.** Per sapere se quella prova vedeva qualcosa ho messo due difetti apposta. Il primo (il confronto che dimentica le mandate) l'ha fermata al terzo passo. Il secondo (togliere un bus lasciando le mandate verso di lui) **è passato**. Il motivo è la rete di cui sopra: il controllo dopo il comando vedeva il progetto sbagliato e rifiutava il comando; e la prova, vedendo un rifiuto pulito, era contenta. La rete che protegge il progetto nascondeva il difetto alla prova. Ora la prova pretende che togliere una cosa che c'è non venga mai rifiutato. È la regola 17 da un lato nuovo: una protezione fa sì che un difetto cambi forma, da «risultato sbagliato» a «rifiuto», e una prova deve guardare anche quella.

**Otto previsioni sui costi, sette giuste.** Molto meglio di P2.2b, perché ho usato i numeri di P2.2b. Quella sbagliata, di otto volte, aveva lo stesso errore di allora: contato il calcolo, dimenticata la scrittura in byte.

### P2.2e: il processo che tiene il progetto, e come gli si parla

Fin qui c'erano quattro librerie e nessun programma. Ora ce ne sono due: `dawos-session`, che tiene aperto un progetto, e `dawos-ctl`, che gli manda comandi da un terminale. È il primo momento in cui il criterio «si spegne di colpo, si riapre, c'è tutto» si può provare con le mani.

**Un socket che consegna messaggi, non byte.** Due processi sulla stessa macchina si parlano con un socket Unix. Quello solito (`SOCK_STREAM`) è un tubo di byte: chi legge deve capire da sé dove finisce un messaggio. Qui si usa `SOCK_SEQPACKET`: ogni invio è un pacchetto, e arriva intero e in ordine o non arriva. Metà degli errori possibili in un protocollo (messaggi incollati, messaggi a metà) non esistono più. Il prezzo: la libreria standard di Rust non lo conosce, e sono servite dieci chiamate al sistema scritte a mano, nell'unico modulo dove il codice non sicuro è permesso.

**Chi sei lo dice il kernel.** Ogni comando nel journal ha un autore. Se lo dichiarasse il client, chiunque potrebbe firmarsi come un altro. Il kernel però sa quale utente ha aperto la connessione, e lo dice a chi glielo chiede (`SO_PEERCRED`). La sessione legge quello e ignora ciò che la busta dichiara. La prova manda una busta con un autore falso e va a leggere nel journal che cosa c'è scritto.

**«Fatto» e «sicuro» sono due notizie.** Scrivere un record in un file costa un microsecondo; farlo arrivare davvero sul disco (`fdatasync`) costa da un decimo di millisecondo a parecchi. Se ogni comando aspettasse il disco, girare una manopola darebbe cento attese al secondo. La sessione risponde «fatto» appena il record è scritto, e al più ogni 100 ms sincronizza tutto insieme e manda a tutti un evento: «fino alla revisione tale è sicuro». Ciò che si può perdere a uno spegnimento è al più un decimo di secondo di comandi, ed era già dichiarato (D-35). Chi vuole la certezza prima di proseguire aspetta l'evento: `dawos-ctl --safe`.

**Un thread solo, apposta.** La sessione serve tutti i client con un thread, un pacchetto alla volta. Sembra povero, ed è la scelta: i comandi hanno un ordine solo, che è quello in cui il thread li prende ed è quello del journal. Nessun lucchetto, nessuna gara. Si può fare perché un comando costa decine di microsecondi. L'unica regola aggiunta: la sessione non aspetta nessuno. Se un client non legge le risposte, è lui a essere chiuso.

**Morire male non è un caso speciale.** Una sessione uccisa non fa nulla prima di morire, e non serve che lo faccia. Il journal ha già tutto: all'apertura si prende l'ultimo punto di ripristino e si riapplicano i record che lo seguono. Il blocco sul progetto lo toglie il kernel quando il processo muore. Il socket resta sul disco, ma nessuno ci ascolta: chi parte dopo lo capisce provando a collegarsi. La chiusura regolare fa due cose in più (un punto di ripristino e un record «chiuso»), che servono a ripartire più in fretta e a saperlo, non a non perdere dati.

**Due difetti trovati perché un pezzo nuovo usava i vecchi.** Il documento dei comandi diceva che sul socket viaggia il JSON; la specifica dice CBOR. E, più serio: un comando letto dal CBOR non veniva controllato per gli argomenti mancanti; lo faceva solo la lettura dal JSON, che fino a ieri era l'unica porta. Nessuna prova di P2.2d poteva vederlo, perché nessuna entrava da lì. Ora il controllo sta dove passano tutti.

**Quattro previsioni su otto, e una ha cambiato il progetto.** Aprire costava più del previsto. Cercando perché, è uscito che l'apertura rileggeva **tutta** la storia del progetto per sapere che cosa si può annullare: 13 µs per ogni record mai scritto. Su un progetto di prova non si vede; su uno vero, dopo un anno, sarebbero stati secondi. Ora si ricordano le ultime diecimila revisioni. L'altra smentita (chiudere) era un'attesa inutile: la sessione, uscendo, preparava un file per sé stessa.

### P2.2f: il disco vero, e la spina

Tutto ciò che P2.2 ha costruito è stato provato su dischi che non sono dischi: una sincronizzazione in un decimo di millisecondo vuol dire che sotto c'è la memoria di un'altra macchina. L'ultimo sottopasso porta i due programmi sul 285K e fa le due domande che solo lì hanno risposta: quanto costa, e se è vero.

**Un programma diventa parte del sistema.** Finché si lancia a mano, un programma gira con l'utente di chi lo lancia. Nell'immagine deve dire chi è e chi gli può parlare. La risposta di Unix è il **gruppo**: il socket appartiene al gruppo `dawos`, e parla alla sessione chi ne fa parte. Non serve una lista di utenti nel programma: la tiene il sistema.

**Un'unità che non si scrive ancora.** Verrebbe naturale dare alla sessione il suo file di systemd. Ma quel file dovrebbe dire quale progetto aprire, e chi lo sa (l'interfaccia) non esiste. Scriverlo ora vorrebbe dire inventare una risposta provvisoria e poi doverla togliere. La sessione parte con un'unità **transitoria**, fatta al momento da un comando, e quella vera si scrive quando partirà insieme al motore.

**Uccidere un processo non è togliere la corrente.** Quando un processo muore, ciò che aveva scritto è nella memoria del kernel, e il kernel lo porta al disco con calma: non si perde nulla. Per questo la prova di P2.2e (SIGKILL) provava la logica del recupero e niente sul disco. Ci sono due gradi in più. Riavviare il kernel all'istante butta via ciò che il kernel teneva in memoria: resta solo ciò per cui `fdatasync` era tornata. Togliere la corrente butta via anche ciò che il **disco** teneva nella sua memoria: resta solo ciò che `fdatasync` ha davvero fatto scrivere. Un disco può mentire su questo, e si scopre solo così.

**Il testimone sta su un'altra macchina.** Come si sa che cosa era «sicuro» un istante prima del buio? Non lo si può chiedere alla macchina che si è spenta. Le risposte di un client viaggiano via SSH fino al PC: l'ultima revisione arrivata lì è una che la sessione aveva dichiarato sicura. Al ritorno il progetto deve essere a quella revisione o oltre. Oltre va bene (il disco può aver scritto più di quanto ha fatto in tempo a dire); prima sarebbe una promessa non mantenuta.

**Uno script che si protegge dalla propria prova.** Lo script copia sé stesso sulla macchina e poi la spegne di colpo. Un file copiato un attimo prima di un taglio è proprio ciò che un taglio può far sparire. Perciò dopo ogni giro lo ricopia, e dopo la copia chiede al disco di scriverlo.

**Una previsione di guaio.** Tra le previsioni ce n'è una che spero sbagliata: il punto di ripristino, fatto sul thread dei comandi, fermerà la sessione per 20–60 ms, perché sul disco vero ogni sincronizzazione costa cinque millisecondi e lì ce ne sono quattro o cinque in fila. Scriverla prima serve a non scoprirla dopo come una sorpresa.

**Com'è andata.** Dodici previsioni su diciotto. La corrente tolta due volte, mentre quattro client scrivevano: il progetto si è riaperto ogni volta esattamente all'ultima revisione che il PC aveva visto dichiarata sicura. Il criterio 5 è raggiunto. La previsione di guaio ha retto oltre le attese: non 20–60 ms di pausa ma 113–131. E una cosa che credevo di sapere era sbagliata: nella home cifrata una sincronizzazione costa quasi quattro volte quella della partizione accanto.

### P2.3a: chi aspetta il disco

La pausa misurata è il primo lavoro del passo nuovo, prima ancora di toccare il motore: tra poco un parametro dovrà arrivare al motore in 20 ms al massimo, e una sessione che ogni mille comandi tace per 60 non può prometterlo.

**Spostare un lavoro non basta: bisogna che il mondo resti coerente mentre è a metà.** Mandare il punto di ripristino su un altro thread è una riga. Il problema è che nel frattempo arrivano comandi. Se vanno nel segmento vecchio, il nuovo nasce già indietro. Se vanno nel nuovo, stanno in un file che non è ancora al sicuro. La soluzione scelta li scrive due volte: nel vecchio mentre il nuovo viene preparato, e poi di nuovo nel nuovo, prima di passarci.

**Un file senza nome non esiste.** Il segmento nuovo viene preparato sotto un nome che l'apertura ignora. Finché non riceve il suo nome vero (una rinomina, che il file system fa tutta o per niente), tutto ciò che contiene è come se non ci fosse. Da qui una regola che sembra pignola ed è il centro: per quel tratto la sessione non dice «sicuro», nemmeno se il disco ha già scritto ogni byte. Sicuro vuol dire «si ritrova dopo», non «è sul disco».

**Una prova che passava anche con il codice rotto.** La prova principale fa quattrocento comandi, copia la cartella a caso 134 volte e la riapre. Passava. Ho tolto la regola del «sicuro»: passava ancora. Ho tolto quella dei record doppi: passava ancora. Su un disco finto le finestre pericolose durano mezzo millisecondo, e una copia a caso non ci cade mai. Una prova a caso dice che il caso comune funziona; per i casi rari serve fermare il programma **nel punto esatto**. Le due prove scritte dopo trattengono l'altro thread a metà, e con quelle ogni regola tolta fa fallire qualcosa. La seconda ha chiesto un passo in più: i record doppi fanno danno solo se tra loro c'è un annullamento, e la prima versione non ne aveva.

Sulla macchina dove il codice è nato, il comando più lento su duemila è passato da 20 ms a meno di uno.

### Che cosa viene dopo

| Passo | Che cosa |
| --- | --- |
| P2.3 | Il motore comandato dalla sessione |
