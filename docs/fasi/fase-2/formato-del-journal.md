# Fase 2 — La forma del journal su disco

Che cosa c'è, byte per byte, nei file di `journal/` e in `manifest.json`. Le decisioni sono nell'[ADR 0029](../../adr/0029-il-journal.md); il codice è `crates/dawos-journal/src/record.rs` (i byte), `manifest.rs` e `journal.rs` (i file). Ciò che sta **dentro** un punto di ripristino è nel [registro dei numeri del progetto](formato-del-progetto.md).

**Forma attuale: 1.0.** Stato: in costruzione fino alla chiusura di P2.2; da allora un cambiamento che un programma vecchio non può saltare alza il numero maggiore.

Tutti i numeri sono scritti con il byte meno significativo per primo (_little endian_).

## I file

| File | Che cos'è |
| --- | --- |
| `journal/NNNNNN.dwj` | Un segmento, numerato da 1 con sei cifre. Quello con il numero più alto è in uso: 64 MiB, zeri dopo l'ultimo record. Gli altri sono chiusi e lunghi quanto ciò che contengono |
| `journal/spare.dwj` | La scorta: 64 MiB di zeri già scritti. Diventa il prossimo segmento con una rinomina |
| `journal/spare.tmp` | La scorta mentre viene scritta. Se c'è all'apertura, è di un lavoro interrotto |
| `journal/next.tmp` | Il prossimo segmento mentre un punto di ripristino viene fatto (P2.3a). Non è un segmento: l'apertura lo cancella |
| `journal/checkpoints/RRRRRRRRRR.cbor` | Il progetto intero alla revisione R (dieci cifre), non compresso |
| `journal/aside/` | Segmenti che un'apertura non ha saputo leggere: spostati qui, mai cancellati dal programma |
| `manifest.json` | La porta d'ingresso: che cos'è questa cartella, per chi la guarda da fuori |
| `.lock` | Vuoto. Chi ha aperto il progetto lo tiene bloccato con `flock` |

## Intestazione di un segmento, 64 byte

| Da | Byte | Che cosa |
| --- | --- | --- |
| 0 | 4 | `DWJ1` |
| 4 | 2 | Forma, numero maggiore (1) |
| 6 | 2 | Forma, numero minore (0) |
| 8 | 16 | Identificativo del progetto |
| 24 | 8 | Numero del segmento, da 1 |
| 32 | 8 | Revisione del suo primo record |
| 40 | 16 | Impronta dell'ultimo record del segmento prima; zeri nel primo segmento |
| 56 | 4 | Zero |
| 60 | 4 | CRC32C dei byte 0–59 |

## Record, 40 byte e il corpo

| Da | Byte | Che cosa |
| --- | --- | --- |
| 0 | 4 | Lunghezza del corpo, senza il riempimento. Al più 16 MiB |
| 4 | 4 | CRC32C dei byte da 8 alla fine, riempimento compreso |
| 8 | 1 | Tipo |
| 9 | 1 | Contrassegni: zero |
| 10 | 6 | Zero |
| 16 | 8 | Revisione del progetto dopo il record |
| 24 | 16 | Impronta: BLAKE3, tagliata a 16 byte, dell'impronta del record prima, dei byte 8–23 di questo e del suo corpo |
| 40 | — | Il corpo, riempito di zeri fino a un multiplo di 8 byte |

Il primo record di un segmento continua l'impronta scritta nell'intestazione.

| Tipo | Nome | Corpo |
| --- | --- | --- |
| 1 | `COMMIT` | Un comando o una transazione, con le modifiche fatte. Vedi sotto |
| 2 | `CHECKPOINT` | Vedi sotto. È il primo record di ogni segmento |
| 3 | `SESSION` | Il progetto è stato aperto o chiuso. Vedi sotto |
| 4 | `MARK` | Un segno messo dall'utente. Vedi sotto |
| 5 | `TAKE` | Una take è cominciata, è arrivata a una lunghezza, è finita. Da definire in P2.5 |

Un tipo sconosciuto ferma la lettura in quel punto, come un record rovinato.

## Corpo di CHECKPOINT

Una mappa CBOR con chiavi numeriche, con le regole del [registro](formato-del-progetto.md).

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Impronta BLAKE3 del file del punto di ripristino | 32 byte | Obbligatorio |
| 2 | Lunghezza del file | Intero | Obbligatorio |

Il file è `journal/checkpoints/RRRRRRRRRR.cbor`, dove R è la revisione del record.

## Corpo di COMMIT

Il codice è `crates/dawos-command/src/commit.rs`, `envelope.rs`, `args.rs` e `crates/dawos-model/src/delta.rs`.

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | I comandi: uno, o quelli di una transazione con in fondo quello che l'ha chiusa | Lista di buste | Obbligatorio |
| 2 | Le modifiche che hanno fatto | Lista di modifiche | Obbligatorio |
| 3 | La revisione che questo record annulla | Intero | Non è un annullamento |
| 4 | La revisione che questo record rifà | Intero | Non è un rifacimento |

All'apertura si applicano **le modifiche**; i comandi non si rieseguono, e servono a dire chi ha fatto che cosa.

## Busta

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Forma della busta | Intero: 1 | Obbligatorio |
| 2 | Identificativo del comando | 16 byte | Obbligatorio |
| 3 | Orologio di chi l'ha mandato, in millisecondi dal 1970 | Intero | 0 |
| 4 | Autore | Mappa: 1 il numero dell'utente di sistema, oppure 2 il nome del servizio | Obbligatorio |
| 5 | Origine | Intero: 0 riga di comando, 1 palette, 2 superficie di controllo, 3 MCP, 4 script, 5 interno | Riga di comando |
| 6 | Transazione | 16 byte | Nessuna |
| 7 | Revisione su cui è stato deciso | Intero | Non detta |
| 8 | Nome del comando | Testo | Obbligatorio |
| 9 | Argomenti | Mappa: la chiave è il numero dell'argomento in [comandi.md](comandi.md) | Nessuno; e non letti, se il programma non conosce il comando |

Un argomento è scritto secondo il suo tipo: un identificativo come 16 byte; dove può essere una traccia o un bus, 17 byte, il primo 1 (traccia) o 2 (bus); una scelta tra parole come il posto della parola nell'elenco, da 0; una tabella come lista di liste di interi.

## Modifica

Dice di una cosa com'era e com'è. Un lato che manca vuol dire «non c'era» o «non c'è più».

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Di che cosa parla | Intero, vedi sotto | Obbligatorio, e per primo |
| 2 | La traccia o il bus in cui sta | 16 byte | Solo per clip e curve |
| 3 | Com'era | Secondo il genere | Non c'era |
| 4 | Com'è | Secondo il genere | Non c'è più |

| Genere | Di che cosa parla | I due lati |
| --- | --- | --- |
| 1 | Il nome del progetto | Testo; entrambi obbligatori |
| 2 | La mappa del tempo, intera | Lista di punti di tempo; entrambi obbligatori |
| 3 | La metrica, intera | Lista di punti di metrica; entrambi obbligatori |
| 4 | Una traccia, senza clip e senza curve | Traccia del [registro](formato-del-progetto.md), con quei due campi assenti |
| 5 | Un bus, senza curve | Bus del registro, con quel campo assente |
| 6 | L'ordine delle tracce | Mappa: 1 gli identificativi, 16 byte l'uno di fila; entrambi obbligatori |
| 7 | L'ordine dei bus | Come sopra |
| 8 | Una clip | Clip del registro |
| 9 | Una curva | Curva del registro; i due lati hanno lo stesso bersaglio |
| 10 | Una risorsa | Risorsa del registro |

Un genere sconosciuto è un errore (regola 3 del registro). Le modifiche di un record si applicano in quest'ordine, qualunque sia quello in cui sono scritte: prima ciò che si aggiunge, poi ciò che cambia, poi ciò che si toglie, infine l'ordine. Una modifica si applica solo se la cosa è com'è scritto nel lato «com'era»: se no il record non è di questo progetto, e l'apertura si ferma.

## Corpo di MARK

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Il comando `history.mark` che ha lasciato il segno; il suo argomento è il nome | Busta | Obbligatorio |

La revisione del record è quella a cui il progetto era: un segno non la cambia.

## Corpo di SESSION

Scritto da `dawos-session` quando apre un progetto e quando lo chiude; la revisione del record è quella a cui il progetto si trova.

| Chiave | Tipo | Che cosa |
| --- | --- | --- |
| 1 | intero | 1 aperto, 2 chiuso |
| 2 | testo | Il programma che scrive e la sua versione |
| 3 | intero | L'orologio della macchina, in millisecondi dal 1970 |

**Un progetto è stato chiuso come si deve** se l'ultimo record dopo il punto di ripristino è un `SESSION` di chiusura (o non ce n'è nessuno). Altrimenti la sessione è finita senza chiudere: non si è perso nulla di ciò che era sicuro, e chi apre lo dice.

## Dove finisce un segmento

Si leggono i record dal byte 64. La lettura si ferma, e ciò che ha letto fin lì è buono, al primo di questi casi:

| Caso | Che cosa vuol dire |
| --- | --- |
| Quaranta byte di zeri, o la fine del file | La fine pulita |
| Lunghezza oltre 16 MiB o oltre la fine del file | Record scritto a metà, o resti |
| CRC che non torna | Record scritto a metà |
| Impronta che non continua quella del record prima | Resti di un uso precedente dello stesso file |
| Tipo sconosciuto, o revisione minore di quella del record prima | Un file che non è stato scritto da questo programma |

## Aprire un progetto

1. Prendere il blocco su `.lock`; se è preso, il progetto è aperto da un altro.
2. Leggere `manifest.json`, se c'è. Una forma maggiore più nuova ferma tutto; ogni altro difetto si annota e si va avanti.
3. Dal segmento con il numero più alto all'indietro: il primo la cui intestazione torna, il cui primo record è un `CHECKPOINT` buono e il cui file ha lunghezza e impronta scritte nel record. I segmenti scartati per strada vanno in `journal/aside/`.
4. Il progetto è quel file più i record che seguono nel segmento, fino a dove finisce.

Tre regole aggiunte in P2.2e:

- **Un `COMMIT` con la revisione del punto di ripristino.** Se un record non entra in ciò che resta del segmento, la sessione fa prima il punto di ripristino (che contiene già quel cambiamento) e poi scrive il record nel segmento nuovo. All'apertura un `COMMIT` la cui revisione non supera quella del punto di ripristino **non si riapplica**: serve solo alla cronologia.
- **Un segmento si legge a pezzi** (1 MiB, poi quattro volte tanto), fermandosi quando la fine dei record è dentro ciò che si è letto. Il risultato è quello della lettura intera; gli zeri che seguono non si leggono.
- **La cronologia di prima del punto di ripristino** si legge dai segmenti precedenti, dall'ultimo all'indietro, finché copre 10 000 revisioni (ADR 0031). Un segmento che manca la accorcia e basta.

Una regola aggiunta in P2.3a:

- **Record oltre il punto di ripristino del segmento successivo.** Un segmento chiuso può contenere record con revisione maggiore di quella con cui comincia il segmento dopo: sono stati scritti mentre quel punto di ripristino veniva fatto, stanno anche nel segmento dopo, e il taglio che li toglie non era ancora avvenuto. Leggendo la cronologia **non si contano**.

## Fare un punto di ripristino

1. Il file del progetto: scritto come `.tmp`, sincronizzato, rinominato; cartella sincronizzata.
2. Il segmento in uso: sincronizzato.
3. Il segmento nuovo (la scorta rinominata): intestazione e record `CHECKPOINT`; sincronizzato, e la cartella.
4. Il segmento vecchio: tagliato alla fine del suo ultimo record.
5. `manifest.json`: riscritto come il file del passo 1.

## Il manifest

JSON, senza numeri con la virgola. Si riscrive solo alla creazione e ai punti di ripristino.

| Campo | Che cosa |
| --- | --- |
| `format` | `"dawos-project"` |
| `format_version.major`, `.minor` | La forma. Un maggiore più nuovo di quello che il programma conosce ferma l'apertura |
| `project_id` | L'identificativo, come testo: `prj_…` |
| `name` | Il nome del progetto |
| `created` | Quando è stato creato, in UTC: `2026-12-08T21:30:00Z` |
| `written_by.dawos`, `.build` | Versione e costruzione del programma che l'ha scritto |
| `sample_rate` | La frequenza del progetto |
| `ticks_per_quarter` | 15 360. Un altro valore è rifiutato |
| `head.revision`, `.segment`, `.checkpoint` | Dove era il progetto all'ultimo punto di ripristino. **Un'indicazione, non la verità**: l'apertura guarda i segmenti |
| `requires.modules` | Lista vuota, per ora |

## Fare un punto di ripristino senza fermare chi scrive

Da P2.3a è il modo ordinario; quello sopra resta per la nascita del progetto, per la chiusura e per un segmento che si riempie. In ogni istante c'è un solo modo valido di aprire.

| Passo | Chi | Che cosa | Se la macchina si ferma qui |
| --- | --- | --- | --- |
| 1 | Thread dei comandi | Prende una copia del progetto alla revisione R e annota dove finisce il segmento. Continua a scrivere nel segmento vecchio | Nulla è cambiato |
| 2 | Altro thread | Il file del progetto a R, sicuro. `journal/next.tmp` (la scorta rinominata) con intestazione e `CHECKPOINT` a R, sicuro | Si apre dal segmento vecchio, con tutto. `next.tmp` viene cancellato |
| 3 | Thread dei comandi | Riscrive in `next.tmp` i record successivi a R e da lì in poi scrive solo lì. Nessuna sincronizzazione | Come sopra: ciò che è stato scritto dopo questo passo è perso, e non è mai stato dichiarato sicuro |
| 4 | Altro thread | Sincronizza il vecchio, poi il nuovo; dà a `next.tmp` il nome di segmento; sincronizza la cartella | Prima del nome come al passo 3; dopo, si apre dal nuovo |
| 5 | Altro thread | Taglia il vecchio dov'era a R; riscrive `manifest.json` | Il vecchio ha record doppi: la regola sopra |

Dal passo 3 alla fine del 4 la sessione non manda la notizia «sicuro».
