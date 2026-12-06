# Fase 2 — Le domande: cinque riproposte e otto nuove

- **Stato**: **decise dall'utente il 2 dicembre 2026**: in tutti i casi l'alternativa raccomandata (tabella qui sotto). D-36, D-38 e il rimedio per A-80 sono stati decisi il 6 dicembre.
- **Origine**: prompt della Fase 2; documento 0, sezione 4.2; [le domande della Fase 1](../fase-1/01-domande-da-d10-a-d21.md), che avevano lasciato D-12, D-13, D-15, D-20 e D-21 per questa fase.
- **Che cosa è cambiato da quando furono scritte**: le misure della Fase 1 ([rapporto](../../misure/fase-1/rapporto.md)); gli ADR da 0021 a 0027; la regola pratica che ogni dipendenza e ogni processo in più hanno un costo che si misura sui core live.

Ogni domanda ha le alternative, che cosa costa ognuna e una raccomandazione. La prima alternativa di ogni tabella è quella che raccomando.

## Le decisioni del 2 dicembre 2026

| Domanda | Decisione |
| --- | --- |
| D-12 | CBOR con `minicbor`, codifica di ogni tipo scritta a mano; nel journal le chiavi sono numeri assegnati una volta e mai riusati |
| D-13 | Comando più modifiche primitive, una transazione per record; in più i record di servizio, compreso `TAKE` |
| D-15 | Nel formato dalla Fase 2: mappa del tempo, automazione dei nodi nativi, ritardo dichiarato dei nodi, mandate e bus, take. **Escluse**: corsie di take e la loro composizione, gruppi e VCA, sidechain, congelamento |
| D-20 | Tick interi, 15 360 per quarto; tempo in nanosecondi per quarto; cambi di tempo a gradini (il campo per le rampe c'è); ogni traccia sceglie base musicale o assoluta; una sola funzione di conversione |
| D-21 | Cronologia lineare unica; annullare scrive un record nuovo; il trasporto non è annullabile; annullare una registrazione lascia il file |
| D-29 | `systemd` avvia e tiene in vita i processi; `dawosd` non si scrive ora; il motore ascolta su un socket da un thread non real-time |
| D-30 | Un terzo processo, `dawos-disk` |
| D-31 | La campagna carica solo i domini `system` e `io`; il dominio anticipativo lo carica la sessione |
| D-32 | 256 tracce stereo in virgola mobile a 32 bit, ciclo di cinque minuti, rumore con un seme per traccia più il conteggio su una traccia; otto coppie di ingressi veri per le tracce live |
| D-33 | L'autore è l'utente di sistema letto dal socket |
| D-34 | La concatenazione dei record da subito, con `blake3` |
| D-35 | Al più 100 ms di comandi; al più 2 secondi di audio se manca la corrente; da confermare dopo la misura di P2.5, prima delle prove |
| D-37 | File di chiave generato sul 285K, tenuto sulla partizione `state`, mai copiato altrove |
| D-38 (6 dicembre) | `dawos-disk` tiene le letture non urgenti sotto un tetto di quantità (per cominciare 400 MB al secondo); nessuno scheduler di I/O del kernel |
| A-80 (6 dicembre) | Un avvio dei flussi in cui l'uscita parte in ritardo si riconosce al primo risveglio e **si rifà** |
| D-36 (6 dicembre) | La sessione compila e manda la struttura compilata; il motore la convalida e ne costruisce la forma eseguibile in un thread non real-time |
| K-16 (6 dicembre) | Vale la numerazione del repository: K-16 è il driver grafico. La pulizia della memoria del kernel è A-78, e nel registro il rischio K-36 |

**Dipendenze approvate** con queste decisioni: `minicbor` 2.3.1, `io-uring` 0.7.17, `blake3` 1.8.9. Entrano nell'elenco quando vengono messe nei sorgenti, dopo la verifica di ciò che portano con sé.

## Quali fermano il lavoro

| Domanda | Tocca | Serve la risposta |
| --- | --- | --- |
| D-29, chi avvia e tiene in vita i processi | P2.1, P2.3 | **Prima del progetto definitivo** |
| D-30, in quale processo sta il disco | P2.1, P2.4, P2.5 | **Prima del progetto definitivo** |
| D-31, il carico della campagna | P2.7, P2.8 | **Prima del progetto definitivo** (decide come si misura il criterio 1) |
| D-12, D-13, D-21 | P2.2 | Prima di P2.2 |
| D-15, D-20, D-33 | P2.2, P2.3 | Prima di P2.2 |
| D-32, D-34 | P2.4, P2.2 | Prima del passo che le usa |
| D-35 | P2.5 | Prima di P2.5 |
| D-37, come si sblocca la home cifrata di prova | P2.0 | **Prima del raccordo** |

## Le cinque riproposte

### D-12 — Codifica del piano di controllo e del journal

**Com'era** (13 novembre): CBOR per socket e journal, JSON come resa per gli strumenti; record a forma fissa solo sul piano real-time.

**Che cosa è cambiato**: nulla nella sostanza. La Fase 1 ha aggiunto un'abitudine: poche dipendenze, e la codifica scritta a mano dove è piccola.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **CBOR, con `minicbor` e la codifica di ogni tipo scritta a mano** | Autodescrittivo, tollera i campi nuovi, si rende in JSON. Ogni campo del journal ha il suo numero scritto nel codice: nessuna macro decide il formato | Più codice da scrivere e da provare |
| CBOR con `ciborium` e `serde` | Meno codice | Il formato su disco lo decidono le macro di `serde`: un campo rinominato nel codice cambia il journal. Una decina di dipendenze in più |
| Un formato a schema fisso | Compatto e veloce | Fragile tra versioni: sbagliato per un journal che deve durare anni |

**Raccomandazione**: la prima, con una regola in più. **Nel journal le chiavi delle mappe sono numeri interi assegnati una volta e mai riusati**, non stringhe: è più compatto, e un nome cambiato nel codice non tocca il formato. La resa in JSON usa i nomi.

### D-13 — Contenuto del journal

**Com'era**: ogni record ha il comando (l'intenzione) e le modifiche primitive al modello con valore vecchio e nuovo; una transazione, un record.

**Che cosa è cambiato**: il prompt chiede che una take in corso sia «annotata nel journal». È un record che non è una modifica del modello.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **Comando più modifiche primitive; in più i record di servizio** (`SESSION`, `MARK`, e uno nuovo, `TAKE`, per le take in corso) | I vecchi progetti si leggono senza il codice dei comandi di allora. L'annullamento è l'applicazione delle modifiche inverse | Il record è più grande: ogni modifica porta il valore vecchio |
| Solo i comandi, rieseguiti all'apertura | Compatto | Lega per sempre la lettura alla logica dei comandi di allora (K-12) |
| Solo le modifiche primitive | Semplice | Si perde l'intenzione: niente cronologia leggibile, niente audit dell'agente |

**Raccomandazione**: la prima. Il criterio 5 («il manifest rigiocato è identico all'originale») si prova proprio così: si applicano le modifiche da un progetto vuoto e si confronta.

### D-15 — Automazione, mappa del tempo e compensazione della latenza

**Com'era**: sì a tutte e tre; comandi, piano e formato del progetto le prevedono dalla Fase 2. Chiedevo anche di confermare o escludere le altre voci di M-02.

**Che cosa è cambiato**: il prompt mette nel perimetro il modello del tempo e l'automazione dei parametri dei nodi nativi, e rimanda alla Fase 4 la compensazione della latenza dei plugin.

Che cosa entra **nel modello e nel formato** dalla Fase 2, e che cosa **funziona** nella Fase 2:

| Voce | Nel formato | Funziona in Fase 2 | Nota |
| --- | --- | --- | --- |
| Mappa del tempo e della metrica | Sì | Sì | Vedi D-20 |
| Automazione dei parametri dei nodi nativi | Sì | Sì: punti e rampe lineari, applicati al campione | Volume, pan, mute e i parametri dei nodi nativi |
| Compensazione della latenza | Sì: ogni nodo dichiara il suo ritardo | Solo i nodi nativi e l'allineamento delle take | I plugin in Fase 4 |
| Mandate e bus | Sì | Sì | Il routing è nel perimetro |
| Take | Sì: una take è una risorsa, un file | Sì: una take per registrazione | — |
| Registrazione a ciclo con corsie di take, e la loro composizione | **No** | No | Propongo di escluderla dall'MVP della fase: è un modello a sé |
| Gruppi e VCA | **No** | No | Propongo la Fase 5, con il mixer |
| Sidechain | Il routing lo permette | No | Serve un nodo che lo usi: Fase 5 |
| Congelamento | **No** | No | Vedi il piano: la variante a 192 kHz si misura senza |

**Raccomandazione**: la tabella. **Ti chiedo di confermare le quattro esclusioni** (corsie di take, gruppi e VCA, sidechain, congelamento): se una deve stare nel formato da subito, va detta ora.

### D-20 — Rappresentazione del tempo musicale

**Com'era**: tick interi, 15 360 per quarto.

**Che cosa è cambiato**: nulla; ma «tick interi» non basta a fare un modello del tempo. Servono altre tre scelte.

| Scelta | Alternative | Raccomandazione |
| --- | --- | --- |
| Come si scrive il tempo metronomico | (a) microsecondi per quarto, interi, come nei file MIDI; (b) battiti al minuto in millesimi; (c) virgola mobile | **(a) in nanosecondi per quarto**, interi: esatto, e la conversione da tick a campioni è un conto tra interi che dà lo stesso risultato su ogni macchina |
| Come cambia il tempo | (a) a gradini; (b) gradini e rampe lineari | **(a) in Fase 2**, con il campo per le rampe già nel formato. Una rampa chiede un integrale esatto: va progettata con calma |
| A che cosa è ancorata una clip | (a) ogni traccia sceglie: tempo musicale o tempo assoluto; (b) tutto in tick; (c) tutto in campioni | **(a)**: una clip audio su una traccia «assoluta» sta a un campione; una clip MIDI o una clip audio su una traccia «musicale» sta a un tick e si sposta se il tempo cambia. È ciò che fanno le DAW che conosci |

**Raccomandazione**: tick interi a 15 360 per quarto, con le tre scelte qui sopra. La conversione è **una sola funzione**, in un crate, usata dalla sessione e dal motore: due implementazioni vorrebbero dire due risultati.

### D-21 — Modello di annullamento

**Com'era**: cronologia lineare unica, con l'autore visibile su ogni voce.

**Che cosa è cambiato**: il criterio 5 chiede che annullamento e ripristino sopravvivano alla chiusura.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **Lineare unica; annullare scrive un record nuovo** che cita quello annullato | La cronologia non si riscrive mai: sopravvive alla chiusura per costruzione. Il formato non impedisce l'annullamento selettivo più avanti | Annullare un'azione vecchia richiede di annullare tutte le successive |
| Cronologie separate per autore | Utile con l'agente | Conflitti tra cronologie: è un problema di ricerca |
| Annullamento selettivo | Potente | Lo stesso problema |

**Raccomandazione**: la prima, con tre precisazioni.

- **Il trasporto non è annullabile** (riproduci, ferma, posiziona): non entra nella cronologia.
- **Una registrazione è una voce sola**: annullarla toglie la clip dal modello. **Il file resta**, perché le risorse sono immutabili; un comando esplicito elimina le risorse che nessuna revisione raggiungibile cita.
- **Dopo un annullamento, un comando nuovo chiude il ramo del ripristino**, come in ogni editor. I record annullati restano nel journal.

## Le otto nuove

### D-29 — Chi avvia e tiene in vita i processi

La specifica 2.3 prevede `dawosd`, che crea le coppie di socket e le consegna ai processi: «nessun processo real-time apre socket per nome». `dawosd` non esiste. Il criterio 4 chiede di uccidere la sessione e il motore, separatamente, e di riaprire il progetto.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **`systemd` avvia ogni processo come servizio; il motore ascolta su un socket in `/run/dawos/`, da un thread non real-time; la sessione si collega e riceve la memoria condivisa come descrittori** | Nessun programma nuovo. Chi muore viene riavviato da `systemd`, e chi resta lo ritrova per nome. Il criterio 4 si prova così com'è | Un processo real-time apre un socket per nome: si allontana dalla specifica 2.3. Lo fa un thread fuori dai core live, prima che l'audio parta |
| Scrivere `dawosd` ora | È il progetto | Un programma in più in una fase già larga (K-32); il suo lavoro oggi lo fa `systemd` |
| La sessione avvia il motore come processo figlio | Semplice | Se la sessione muore, chi riavvia chi? Il motore deve sopravvivere alla sessione |

**Raccomandazione**: la prima. `dawosd` resta nel progetto per quando servirà ciò che `systemd` non fa (l'host dei plugin, i permessi per processo): Fase 4.

### D-30 — In quale processo sta il disco

Chi legge i file per la riproduzione e scrive le take: sono thread del dominio `io`, con `io_uring`. Ma di quale processo?

Il dato della Fase 1 che conta: **un processo che restituisce o rimappa memoria fa svuotare la TLB a tutti i core su cui girano i suoi thread** (A-75). Se i thread del disco stanno nel processo del motore, ogni loro mossa sulla memoria arriva ai core live.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **Un terzo processo, `dawos-disk`**: riceve dal motore e dalla sessione la memoria condivisa (i buffer circolari delle tracce) e i descrittori dei file | Tutto ciò che parla con il kernel sta in un altro spazio di indirizzi: l'ADR 0021 vale per costruzione. Se il motore muore, ciò che era nei buffer di registrazione viene scritto lo stesso. Se la sessione muore, riproduzione e registrazione continuano | Un processo e un protocollo in più. I buffer circolari sono memoria condivisa tra processi, non strutture di un processo solo |
| Nel processo del motore, su thread del dominio `io` | Un processo in meno; i buffer sono memoria normale | Stesso spazio di indirizzi dei thread live: `io_uring` crea thread del kernel per conto del processo, e ogni mappatura che cambia è un ingresso sui core live. La regola «mai restituire memoria» va fatta rispettare a mano anche lì |
| Nella sessione | È dove il prompt mette tutto ciò che non è real-time | `kill -9` della sessione ferma la riproduzione e la registrazione: il criterio 4 si rispetta, ma l'audio si interrompe |

**Raccomandazione**: la prima. È la più costosa da scrivere e la più coerente con ciò che la Fase 1 ha misurato. Se preferisci cominciare dalla seconda e misurare, il protocollo tra i thread si può tenere uguale, e il processo si separa dopo: ma lo scostamento va deciso ora.

### D-31 — Il carico della campagna, ora che il dominio anticipativo è nostro

Nelle fasi 0 e 1 la campagna caricava tutti i core non live: 0–3, 8–15 e 16–19. In questa fase i core 0–3 e 8–15 fanno il calcolo anticipativo, e il criterio 1 chiede che non superino il 75 %.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **La campagna carica solo i domini `system` e `io`** (16–23): disco, rete, memoria, raffiche. Il dominio anticipativo lo carica la sessione di riferimento, ed è lì che si misura il 75 % | Il criterio è misurabile: ciò che gira su quei core è la DAW. Il disturbo vero resta: disco e rete arrivano agli stessi core `io` dello streaming | La macchina è meno «piena» che nelle fasi precedenti; la potenza del processore la decide la sessione |
| La campagna come prima, e il 75 % si misura al netto | Stesso carico delle altre fasi | «Al netto» non esiste: il carico toglie tempo ai thread anticipativi, e il buffer d'incontro si svuota |
| Nessuna campagna: solo la sessione | Semplice | Il prompt la chiede, e disco e rete sono il disturbo che conta |

**Raccomandazione**: la prima, con il disco della campagna com'è oggi (un file sulla partizione `shared`, sullo stesso disco fisico della home cifrata: si contendono il disco, non il file system) e il traffico di rete come in P1.10.

### D-32 — Com'è fatta la sessione di riferimento sul disco

R-04 dice 256 tracce, 8 nodi di carico per traccia, 16 live. Non dice il formato dei file né la durata.

| Scelta | Alternative | Raccomandazione |
| --- | --- | --- |
| Canali per traccia | Stereo; mono | **Stereo**: l'ADR 0011 definisce il costo per coppia di campioni. 197 MB al secondo letti dal disco _(calcolo)_ |
| Formato dei file | Virgola mobile a 32 bit; interi a 24 bit | **Virgola mobile a 32 bit**: nessuna conversione, ed è il formato delle take |
| Durata del ciclo | 5 minuti (55 GiB); 10 minuti (110 GiB); 1 minuto (11 GiB) | **5 minuti**: il ciclo riparte 288 volte in 24 ore, e il posizionamento a ogni ritorno è parte della prova |
| Contenuto | Rumore con un seme per traccia; silenzio; il conteggio su ogni traccia | **Rumore con un seme per traccia, più il conteggio di P1.5 su una traccia che esce verso il cavo**: il rumore fa lavorare i filtri come audio vero (niente denormali, niente zeri), il conteggio dice se un campione è fuori posto |
| Le 16 tracce live | Ingressi veri della scheda; file trattati come live | **Otto coppie di ingressi veri** della Scarlett, che ne ha diciotto: è ciò che «live» vuol dire |

**Raccomandazione**: la colonna di destra. Ti chiedo soprattutto la terza riga: decide lo spazio su disco.

### D-33 — Chi è l'autore, finché non ci sono gli utenti

Il criterio 5 dice «ogni comando ha il suo autore». Gli utenti veri arrivano in Fase 6; oggi sull'immagine tutto gira come `root`.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **L'autore è l'utente di sistema letto dal socket (`SO_PEERCRED`)**, scritto dalla sessione e mai creduto al client; l'origine (`script`, `shell`…) la dichiara il client | È il meccanismo definitivo. In Fase 2 l'autore sarà quasi sempre `root`, ed è scritto nel rapporto | L'autore oggi distingue poco |
| Un nome dichiarato dal client | Più vario nelle prove | È ciò che la specifica vieta: un client potrebbe dichiararsi chiunque |

**Raccomandazione**: la prima. Per provare che l'autore è davvero quello del socket, una prova lancia `dawos-ctl` da un secondo utente di sistema creato per l'occasione.

### D-34 — La concatenazione dei record del journal

La specifica 2.6 mette in ogni record un'impronta BLAKE3 del record precedente: una modifica a posteriori del journal si vede. Serve all'audit delle azioni dell'agente, che arriva dopo l'MVP.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **Il campo c'è da subito (16 byte) e si riempie da subito, con `blake3`** | Il formato nasce completo: nessuna migrazione. Serve anche al recupero: in un segmento riusato, un record vecchio non concatena con il nuovo e si riconosce | Una dipendenza in più (`blake3` 1.8.9, con quattro crate piccoli al seguito _(da verificare)_) |
| Il campo c'è, ma contiene un CRC a 64 bit del precedente | Nessuna dipendenza; serve al recupero | Non protegge da una modifica intenzionale: quando arriverà l'agente servirà una versione nuova del formato |
| Niente campo | Semplice | Migrazione certa |

**Raccomandazione**: la prima. È l'unica dipendenza che propongo di far entrare per una ragione di formato e non di comodità: il journal dura anni (K-34).

### D-35 — Quanto si può perdere in un crash

Il criterio 4 chiede di dichiarare **prima** della prova quanto si perde al massimo. È una scelta tra sicurezza e lavoro del disco.

| Che cosa | Proposta | Che cosa costa |
| --- | --- | --- |
| Comandi (journal) | Al più gli ultimi **100 ms**: sincronizzazione raggruppata, come nella specifica 2.6; immediata all'inizio e alla fine di una registrazione | Una `fdatasync` ogni 100 ms quando ci sono comandi |
| Audio di una take, se muore la sessione | **Nulla**, se il disco sta fuori dalla sessione (D-30) | — |
| Audio di una take, se muore il motore | Al più **un periodo** (2 ms), se il disco sta fuori dal motore: ciò che era nei buffer viene scritto | — |
| Audio di una take, se manca la corrente | Al più **gli ultimi 2 secondi**: una `fdatasync` al secondo per file, più ciò che è ancora nei buffer | Sedici `fdatasync` al secondo durante la registrazione. Nella home cifrata su loop, nella Fase 0, costavano 5–6 ms l'una su spazio già scritto e 10–13 su un file che cresce _(misurato con un file, non con sedici)_: una take scrive su spazio preallocato ma **non ancora scritto**, e non so in quale dei due casi cada. Lo misura il raccordo |
| L'intestazione del file | Sempre valida: la lunghezza si aggiorna a ogni sincronizzazione; al recupero vale la lunghezza scritta nel journal | — |

**Raccomandazione**: questi numeri come dichiarazione di partenza; li confermo o li cambio dopo la misura di P2.5, **prima** delle trenta prove.

### D-37 — Come si sblocca la home cifrata di prova

I progetti stanno da subito in un'immagine LUKS2 su loop (prompt aggiornato). `systemd-homed`, che la sbloccherà con la parola d'ordine dell'utente, arriva in Fase 6. Fino ad allora l'immagine va creata e aperta a mano, e **nessuna chiave entra nel repository**.

| Alternativa | A favore | Contro |
| --- | --- | --- |
| **Un file di chiave generato sul 285K alla creazione dell'immagine, tenuto in `/var/lib/dawos/` (partizione `state`), mai copiato altrove**; un servizio apre l'immagine all'avvio | Nessuna chiave nel repository né sul PC. Le misure partono senza che nessuno digiti nulla: serve per le 24 ore e per i trenta riavvii delle prove di crash | La chiave sta in chiaro accanto ai dati: protegge da nulla. È dichiarato: è una home di prova, e misura il costo della cifratura, non la sua sicurezza |
| Una parola d'ordine digitata a ogni avvio | Più vicino all'uso vero | Dieci riavvii bruschi di fila chiedono dieci volte la parola d'ordine; nessuna misura parte da sola |
| Il TPM | È il meccanismo di `state` e `shared` in Fase 6 | Lavoro della Fase 6 anticipato |

**Raccomandazione**: la prima. Le opzioni dell'immagine sono quelle dell'ADR 0004 (`no_read_workqueue` e `no_write_workqueue` scritte nell'intestazione; dentro, XFS con `reflink`), così ciò che si misura è ciò che `homed` creerà.

### D-38 — Come si protegge il disco dalla cache anticipativa

Nata dalla misura di P2.0b (5 dicembre 2026). Alternative, numeri e raccomandazione sono nella [guida del raccordo](P2.0-raccordo.md#domanda-d-38--come-si-protegge-il-disco-dalla-cache-anticipativa): un tetto alla quantità letta da chi non è urgente, dentro `dawos-disk`, invece dello scheduler del kernel. **Decisa dall'utente il 6 dicembre 2026: il tetto in `dawos-disk`**, nessuno scheduler del kernel. È uno scostamento dal prompt (priorità di I/O per richiesta), da dichiarare nel rapporto della fase.

## Come rispondere

Basta l'elenco delle sigle con la scelta: «D-12 la prima, D-15 confermo le esclusioni tranne…». Dove scegli la raccomandazione puoi scrivere solo «tutte le raccomandate, tranne…».
