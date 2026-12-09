# Fase 2 — Il protocollo del socket della sessione

Che cosa passa sul canale C1, tra `dawos-session` e i suoi client (`dawos-ctl` oggi; l'interfaccia e l'agente più avanti). Prodotto di P2.2e (progetto [P2.1](P2.1-progetto-sessione-journal-tempo.md), sezione 2; specifica 2.3 del [documento 0](../../00-revisione-specifiche-fase0.md); ADR [0028](../../adr/0028-processi-della-daw.md)).

**La fonte è il codice**: `crates/dawos-codec/src/frame.rs` (la trama) e `crates/dawos-session/src/wire.rs` (i corpi). I comandi che viaggiano nelle richieste sono in [comandi.md](comandi.md).

## Il socket

Un socket Unix di tipo `SOCK_SEQPACKET` in `/run/dawos/session.sock` (altrove con `--socket`). Ogni pacchetto arriva intero e in ordine, o non arriva: non serve cercare dove finisce un messaggio. Il file ha permessi `0660`: parla alla sessione chi può scriverci. Il gruppo è `dawos` (P2.2f): lo dà chi avvia la sessione (`Group=dawos` nell'unità di systemd), e un client entra perché ne fa parte. Per guardare un progetto senza sessione c'è `dawos-ctl log CARTELLA [N]`, che legge il journal dal disco e non passa dal socket.

Chi sta all'altro capo lo dice il kernel (`SO_PEERCRED`), al momento della connessione. È quell'utente l'**autore** di ogni comando mandato da lì, qualunque cosa dica la busta (ADR 0031, punto 6).

## La trama

Un pacchetto è una trama: 16 byte di intestazione e un corpo CBOR. Al più 64 KiB in tutto.

| Posizione | Byte | Campo |
| --- | --- | --- |
| 0 | 4 | `DWIP` |
| 4 | 1 | Versione maggiore del protocollo: 1 |
| 5 | 1 | Tipo: 1 `HELLO`, 2 `REQ`, 3 `RES`, 4 `EVT`, 5 `ERR`, 6 `CANCEL` |
| 6 | 2 | Flag, little endian |
| 8 | 8 | Correlazione, little endian: la sceglie chi chiede, la ripete chi risponde |
| 16 | — | Il corpo: un elemento CBOR |

| Flag | Che cosa |
| --- | --- |
| Bit 0 | Descrittori allegati (`SCM_RIGHTS`). Non usato su C1 |
| Bit 1 | Il corpo è nel primo descrittore allegato. Non usato su C1 |
| Bit 2 | Il corpo continua nella trama seguente con la stessa correlazione. **Aggiunto in P2.2e** |

Una risposta più lunga di una trama (il progetto intero) viaggia in più trame `RES`, tutte con il bit 2 tranne l'ultima; i corpi, uno dopo l'altro, sono l'elemento CBOR.

Ogni corpo è una mappa con chiavi numeriche in ordine crescente, come nel journal. Chi legge salta le chiavi che non conosce.

## HELLO

La prima trama di ciascun lato. Parla prima il client.

| Chiave | Tipo | Che cosa |
| --- | --- | --- |
| 1 | testo | Il ruolo: `session`, `ctl` |
| 2 | intero | La versione più bassa del protocollo di C1 che si parla |
| 3 | intero | La più alta |
| 4 | testo | Il programma e la sua versione |

La sessione sceglie la versione più alta che entrambi parlano e risponde con un `HELLO` in cui 2 e 3 sono quella. Se non ce n'è una in comune risponde `ERR` con codice `version` e chiude. Oggi esiste solo la versione 1.

## REQ

| Chiave | Tipo | Che cosa |
| --- | --- | --- |
| 1 | intero | Che cosa si chiede: 1 un comando, 2 lo stato, 3 il progetto, 4 chiudere |
| 2 | mappa | La busta del comando (solo con 1): la stessa mappa che va nel journal, vedi [formato-del-journal.md](formato-del-journal.md) |

Il campo autore della busta c'è e **non viene letto**: la sessione lo riscrive.

## RES

A un comando, la risposta:

| Chiave | Tipo | Che cosa |
| --- | --- | --- |
| 1 | intero | Fatto: la revisione del progetto dopo il comando |
| 2 | lista di testi | Fatto: gli identificativi di ciò che il comando ha creato, in forma di testo (`trk_…`) |
| 3 | testo | Rifiutato: il codice del rifiuto (vedi [comandi.md](comandi.md)) |
| 4 | testo | Rifiutato: il motivo a parole |

Ci sono 1 e 2 oppure 3 e 4. Un rifiuto è una risposta, non un errore.

**«Fatto» vuol dire scritto, non ancora sicuro.** La risposta parte quando il progetto è cambiato e il record è nel file. Che sia sul disco lo dice, entro 100 ms, l'evento `safe` (decisione D-35). Con `--sync-ms 0` la sessione rende sicuro ogni comando prima di rispondere.

Allo stato:

| Chiave | Tipo | Che cosa |
| --- | --- | --- |
| 1 | 16 byte | Il progetto |
| 2 | testo | Il suo nome |
| 3 | intero | La frequenza |
| 4 | intero | La revisione |
| 5 | intero | La revisione sicura sul disco |
| 6 | intero | Quante revisioni si possono annullare |
| 7 | intero | Quante rifare |
| 8 | 16 byte | La transazione aperta, se c'è |
| 9 | intero | Il segmento del journal in uso |
| 10 | intero | I client collegati |

Al progetto: 1 la revisione, 2 i byte del file del progetto ([formato-del-progetto.md](formato-del-progetto.md)). A chiudere: 1 la revisione a cui il progetto è stato chiuso; arriva dopo che la chiusura è sul disco.

## EVT

Detti a tutti i client che hanno fatto `HELLO`, con correlazione zero.

| Chiave 1 | Nome | Chiave 2 | Quando |
| --- | --- | --- | --- |
| 1 | `safe` | La revisione | Tutto fino a quella revisione è sul disco |
| 2 | `changed` | La revisione | Il progetto è cambiato. Non va a chi ha mandato il comando: lo sa dalla risposta |
| 3 | `closing` | La revisione | La sessione sta chiudendo il progetto |

Un evento sconosciuto si ignora.

## ERR

La richiesta non è stata capita o servita. Corpo: 1 un codice, 2 il motivo a parole.

| Codice | Quando | Poi |
| --- | --- | --- |
| `bad_frame` | Il pacchetto non è una trama, o è più lungo di una trama | La sessione chiude la connessione |
| `no_hello` | La prima trama non è un `HELLO` | Chiude |
| `version` | Nessuna versione in comune | Chiude |
| `busy` | Troppi client (32) | Chiude |
| `bad_request` | Una richiesta sconosciuta, o una busta i cui argomenti non sono dei tipi giusti | La connessione resta |
| `not_allowed` | Chiudere, chiesto da chi non è l'utente della sessione né l'amministratore | Resta |

## CANCEL

Accettato e ignorato: nulla di ciò che fa la sessione dura abbastanza da essere abbandonato.

## Che cosa garantisce la sessione

- **Un ordine solo.** Un thread serve tutti i client; un comando è fatto per intero prima che si guardi il successivo. L'ordine dei comandi è l'ordine dei record nel journal.
- **Non aspetta nessuno.** Se una risposta non entra nel socket di un client che non legge, è quel client a essere chiuso. Le parti di una risposta lunga aspettano al più mezzo secondo in tutto.
- **Un client che se ne va** lascia cadere la sua transazione, se ne aveva una aperta.
- **Un comando mandato due volte** con lo stesso identificativo si fa una volta: chi non ha ricevuto la risposta può rimandarlo.
