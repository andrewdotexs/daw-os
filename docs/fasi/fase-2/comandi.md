# Fase 2 — I comandi

L'elenco di ciò che si può chiedere a un progetto, con argomenti e rifiuti. È il primo prodotto di P2.2 (progetto [P2.1](P2.1-progetto-sessione-journal-tempo.md), sezione 5).

**La fonte è il codice**: `crates/dawos-command/src/spec.rs`. Da quella tabella vengono il controllo di ciò che un client manda, la scrittura nel journal e la resa in JSON. Una prova (`the_document_of_the_commands_says_what_the_list_says`) fallisce se questo documento e la tabella non dicono la stessa cosa: nome, numero, tipo e obbligatorietà di ogni argomento.

**Che cosa c'è e che cosa manca.** Qui ci sono i 45 comandi che cambiano il **modello** e la sua cronologia. Gli spazi di nomi `transport`, `record` e `midi` comandano il motore e arrivano con lui (P2.3, P2.5, P2.6). Rispetto all'elenco di P2.1 tre spazi sono nuovi: `curve`, `resource` e `meter`.

## La busta

Ogni comando viaggia in una busta: **la stessa mappa CBOR sul socket e nel journal** ([protocollo-della-sessione.md](protocollo-della-sessione.md), [formato-del-journal.md](formato-del-journal.md)). Il JSON qui sotto è come la mostrano gli strumenti e come `dawos-ctl` la prende da una persona (`dawos-ctl send`); `v`, `id` e `issued_at`, se mancano, li mette lui. _(Corretto in P2.2e: fino a P2.2d questo documento diceva che sul socket viaggia il JSON.)_

```json
{
  "v": 1,
  "id": "cmd_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0f",
  "issued_at": 1796000000000,
  "origin": "shell",
  "txn": "txn_0193285a-11f0-7b3c-8d2e-000000000001",
  "base_rev": 12,
  "cmd": "track.rename",
  "args": { "track": "trk_0193285a-11f0-7b3c-8d2e-000000000002", "name": "Voce" }
}
```

| Campo | Serve | Che cosa |
| --- | --- | --- |
| v | Sì | La forma della busta: 1 |
| id | Sì | L'identificativo del comando, scelto da chi lo manda. Un comando mandato due volte con lo stesso identificativo si fa una volta sola, e la seconda riceve la risposta della prima |
| issued_at | No | L'orologio di chi manda, in millisecondi dal 1970. Si mostra, non decide nulla |
| origin | No | Da dove viene: shell (se manca), palette, control_surface, mcp, script, internal |
| txn | No | La transazione di cui fa parte |
| base_rev | No | La revisione su cui il comando è stato deciso. Se il progetto è a un'altra, il comando è rifiutato (stale) |
| cmd | Sì | Il nome del comando |
| args | Secondo il comando | Gli argomenti, per nome |

**L'autore non si manda.** Lo scrive la sessione, da ciò che il kernel dice dell'altro capo del socket ([ADR 0031](../../adr/0031-annullamento.md), punto 6). Un campo `author` nella busta di un client non viene letto.

**Gli identificativi di ciò che si crea li fa la sessione**, non il client: la risposta li porta. Così due client non possono inventare lo stesso identificativo, e il controllo dopo un comando può guardare solo ciò che il comando ha toccato.

**I posti nel tempo** (`at`) sono numeri interi sull'orologio della traccia o del bus su cui stanno: tick se è musicale (15 360 per quarto), campioni del progetto se è assoluto. I guadagni sono millesimi di decibel, da −144 000 a 24 000.

## La risposta

```json
{ "id": "cmd_…", "applied": { "revision": 13, "made": ["trk_…"] } }
```

```json
{ "id": "cmd_…", "refused": { "code": "not_found", "what": "nothing in the project is trk_…" } }
```

`applied` vuol dire: il modello è aggiornato e il record è stato dato al journal. Quando il record è al sicuro sul disco, e quando il motore ha il piano nuovo, sono eventi separati (P2.2e, P2.3). In una transazione `applied` vuol dire: fatto sulla copia della transazione, e la revisione è ancora quella di prima.

Un comando rifiutato **non cambia nulla**. Un comando che non cambia nulla (rinominare con lo stesso nome) risponde `applied` con la revisione di prima e non scrive niente nel journal.

## I rifiuti

| Che cosa è successo | Codice |
| --- | --- |
| Ciò che è arrivato non è una busta | `bad_envelope` |
| Nessun comando con quel nome | `unknown_command` |
| Un argomento sconosciuto, mancante, del tipo sbagliato, fuori dai limiti; o due che non vanno insieme | `bad_argument` |
| Nel progetto non c'è nulla con quell'identificativo | `not_found` |
| Il progetto non sarebbe più uno che può esistere: un nome vuoto, un pezzo che esce dalla risorsa, un anello di bus… | `not_allowed` |
| Il tempo o la metrica non sarebbero validi | `bad_time` |
| Il progetto non è alla revisione di `base_rev` | `stale` |
| Una transazione è aperta, e il comando non ne fa parte | `busy` |
| Il comando nomina una transazione che non è aperta, o che è di un altro autore | `no_transaction` |
| Niente da annullare | `nothing_to_undo` |
| Niente da rifare | `nothing_to_redo` |
| Qualcosa usa ancora ciò che si vuole togliere | `in_use` |
| La cronologia non combacia con il progetto: un difetto del programma | `broken` |

`bad_envelope`, `unknown_command`, `bad_argument`, `not_found`, `not_allowed`, `stale`, `busy` e `no_transaction` può darli qualunque comando. Sotto ogni comando sono scritti solo i rifiuti che gli sono propri.

## Le transazioni

- `txn.begin` apre una transazione e ne restituisce l'identificativo. I comandi che lo portano nel campo `txn` lavorano su una copia del progetto, che nessun altro vede.
- `txn.commit` la chiude: **un record solo** nel journal, **una revisione**, un solo passo di annullamento. Se la transazione non ha cambiato nulla non scrive nulla.
- `txn.abort`, cinque secondi di silenzio, o il client che se ne va: la copia si butta e non resta niente.
- **Una transazione alla volta.** Finché è aperta, ogni comando che non ne fa parte riceve `busy` e va rimandato. I cinque secondi di silenzio sono il massimo che un client può far aspettare gli altri.
- Un comando rifiutato dentro una transazione lascia la transazione com'era.

## L'annullamento

- **Una cronologia sola**, in linea: `history.undo` annulla l'ultimo cambiamento non annullato, di chiunque sia.
- Annullare **scrive un record nuovo**, che nomina la revisione annullata e porta le sue modifiche rovesciate. La revisione cresce. Niente si riscrive: per questo la cronologia si ritrova dopo una chiusura e dopo una caduta.
- `history.redo` rifà l'ultimo annullato. **Un cambiamento nuovo dopo un annullamento chiude ciò che si poteva rifare.**
- `history.mark` lascia un segno con un nome: un record che non cambia il progetto né la revisione, e non si annulla.
- Il trasporto non entra nella cronologia.

## Comandi: il progetto

### `project.rename`

Cambia nome al progetto.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `name` | 1 | testo | sì | Il nome nuovo |

## Comandi: le tracce

### `track.add`

Aggiunge una traccia. Crea una traccia: la risposta ne porta l'identificativo.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `name` | 1 | testo | sì | Il nome |
| `content` | 2 | `audio`, `midi` | no | Che cosa porta; audio se manca |
| `channels` | 3 | intero, da 1 a 2 | no | 1 o 2; 2 se manca |
| `base` | 4 | `musical`, `absolute` | no | Il suo orologio; musicale se manca |
| `at` | 5 | intero, da 0 a 65535 | no | Il posto tra le tracce, da 0; in fondo se manca |

### `track.remove`

Toglie una traccia, con le sue clip.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |

### `track.rename`

Cambia nome a una traccia.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `name` | 2 | testo | sì | Il nome nuovo |

### `track.move`

Sposta una traccia tra le tracce.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `to` | 2 | intero, da 0 a 65535 | sì | Il posto, da 0 |

### `track.strip`

Imposta guadagno, pan e muto di una traccia; ciò che manca resta com'è.

Rifiuti propri: `bad_argument` se mancano tutti e tre.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `gain` | 2 | intero, da -144000 a 24000 | no | Guadagno, in millesimi di decibel |
| `pan` | 3 | intero, da -1000 a 1000 | no | Pan, da −1000 (sinistra) a 1000 (destra) |
| `muted` | 4 | vero o falso | no | Se è muta |

### `track.arm`

Arma una traccia per la registrazione, o la disarma.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `armed` | 2 | vero o falso | sì | Se registra |

### `track.live`

Mette una traccia sul percorso live, o la toglie.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `live` | 2 | vero o falso | sì | Se è suonata ora |

### `track.input`

Dice da dove una traccia prende ciò che registra.

Rifiuti propri: `bad_argument` se gli argomenti non vanno con `source`; `not_allowed` se l'ingresso non è di ciò che la traccia porta.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `source` | 2 | `none`, `hardware`, `midi` | sì | Che genere di ingresso |
| `first` | 3 | intero, da 1 a 256 | no | Per `hardware`: il primo canale della scheda, da 1 |
| `port` | 4 | intero, da 0 a 65535 | no | Per `midi`: la porta, con il suo numero nell'elenco della sessione |
| `channel` | 5 | intero, da 1 a 16 | no | Per `midi`: un canale solo; tutti se manca |

### `track.base`

Passa una traccia all'altro orologio; clip e curve restano dove suonano.

Rifiuti propri: `not_allowed` per una traccia MIDI portata all'orologio assoluto.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `base` | 2 | `musical`, `absolute` | sì | L'orologio |

## Comandi: i bus

### `bus.add`

Aggiunge un bus. Crea un bus: la risposta ne porta l'identificativo.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `name` | 1 | testo | sì | Il nome |
| `channels` | 3 | intero, da 1 a 2 | no | 1 o 2; 2 se manca |
| `base` | 4 | `musical`, `absolute` | no | Il suo orologio; musicale se manca |
| `at` | 5 | intero, da 0 a 65535 | no | Il posto tra i bus, da 0; in fondo se manca |
| `assistant` | 6 | vero o falso | no | Il bus del metronomo: non manda a nessun bus |

### `bus.remove`

Toglie un bus; ciò che andava a lui non va più da nessuna parte.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `bus` | 1 | `bus_…` | sì | Il bus |

### `bus.rename`

Cambia nome a un bus.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `bus` | 1 | `bus_…` | sì | Il bus |
| `name` | 2 | testo | sì | Il nome nuovo |

### `bus.move`

Sposta un bus tra i bus.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `bus` | 1 | `bus_…` | sì | Il bus |
| `to` | 2 | intero, da 0 a 65535 | sì | Il posto, da 0 |

### `bus.strip`

Imposta guadagno, pan e muto di un bus; ciò che manca resta com'è.

Rifiuti propri: `bad_argument` se mancano tutti e tre.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `bus` | 1 | `bus_…` | sì | Il bus |
| `gain` | 2 | intero, da -144000 a 24000 | no | Guadagno, in millesimi di decibel |
| `pan` | 3 | intero, da -1000 a 1000 | no | Pan, da −1000 (sinistra) a 1000 (destra) |
| `muted` | 4 | vero o falso | no | Se è muta |

## Comandi: le uscite e le mandate

### `route.output`

Dice dove una traccia o un bus manda ciò che produce.

Rifiuti propri: `bad_argument` se gli argomenti non vanno con `to`; `not_allowed` per un bus che non c'è, per un bus verso sé stesso, per un anello, per il bus del metronomo verso un bus.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `from` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `to` | 2 | `none`, `bus`, `hardware` | sì | Che genere di uscita |
| `bus` | 3 | `bus_…` | no | Per `bus`: quale |
| `first` | 4 | intero, da 1 a 256 | no | Per `hardware`: il primo canale della scheda, da 1 |

### `route.send`

Aggiunge una mandata verso un bus, o cambia quella che c'è.

Rifiuti propri: `not_allowed` come `route.output`.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `from` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `to` | 2 | `bus_…` | sì | Il bus a cui manda |
| `gain` | 3 | intero, da -144000 a 24000 | no | Il guadagno; se manca resta com'è, o 0 per una mandata nuova |
| `pre` | 4 | vero o falso | no | Presa prima del fader; se manca resta com'è, o no per una mandata nuova |

### `route.unsend`

Toglie una mandata.

Rifiuti propri: `not_found` se la mandata non c'è.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `from` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `to` | 2 | `bus_…` | sì | Il bus a cui manda |

## Comandi: i nodi

### `node.add`

Aggiunge un nodo alla catena di una traccia o di un bus. Crea un nodo: la risposta ne porta l'identificativo.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `on` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `kind` | 2 | testo | sì | Il nome del nodo nativo |
| `at` | 3 | intero, da 0 a 65535 | no | Il posto nella catena, da 0; in fondo se manca |
| `delay` | 4 | intero, da 0 a 4294967295 | no | Il ritardo che dichiara, in campioni; 0 se manca |

### `node.remove`

Toglie un nodo, con le curve che lo muovono.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `node` | 1 | `nod_…` | sì | Il nodo |

### `node.move`

Sposta un nodo nella sua catena.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `node` | 1 | `nod_…` | sì | Il nodo |
| `to` | 2 | intero, da 0 a 65535 | sì | Il posto, da 0 |

### `node.param`

Imposta un parametro di un nodo, o lo rimette com'è nel nodo.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `node` | 1 | `nod_…` | sì | Il nodo |
| `param` | 2 | intero, da 0 a 4294967295 | sì | Il numero del parametro |
| `value` | 3 | intero | no | Il valore; se manca torna quello del nodo |

### `node.bypass`

Fa passare il suono accanto a un nodo, o di nuovo attraverso.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `node` | 1 | `nod_…` | sì | Il nodo |
| `bypassed` | 2 | vero o falso | sì | Se il suono gli passa accanto |

## Comandi: le curve di automazione

### `curve.set`

Dà a una traccia o a un bus una curva di automazione, al posto di quella che ha.

Rifiuti propri: `bad_argument` se `node` e `param` non vanno con `target`; `not_allowed` per una curva vuota, punti non in ordine, un valore fuori dai limiti del bersaglio.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `on` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `target` | 2 | `gain`, `pan`, `mute`, `param` | sì | Che cosa muove la curva |
| `node` | 3 | `nod_…` | no | Il nodo, quando il bersaglio è un parametro |
| `param` | 4 | intero, da 0 a 4294967295 | no | Il numero del parametro |
| `points` | 5 | tabella a 3 colonne | sì | Righe di: posto, valore, forma (0 a gradino, 1 in linea retta) |

### `curve.clear`

Toglie una curva.

Rifiuti propri: `not_found` se la curva non c'è.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `on` | 1 | `trk_…` o `bus_…` | sì | La traccia o il bus |
| `target` | 2 | `gain`, `pan`, `mute`, `param` | sì | Che cosa muove la curva |
| `node` | 3 | `nod_…` | no | Il nodo, quando il bersaglio è un parametro |
| `param` | 4 | intero, da 0 a 4294967295 | no | Il numero del parametro |

## Comandi: le risorse

### `resource.add`

Dichiara che un file è del progetto. Crea una risorsa: la risposta ne porta l'identificativo.

Rifiuti propri: `bad_argument` se `rate`, `channels` e `format` non vanno con `media`.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `media` | 1 | `audio`, `midi` | sì | Che cos'è |
| `length` | 2 | intero, da 0 | sì | Campioni per l'audio, tick per il MIDI |
| `rate` | 3 | intero, da 0 | no | Audio: frequenza del file, in campioni al secondo |
| `channels` | 4 | intero, da 1 a 255 | no | Audio: canali del file |
| `format` | 5 | `int16`, `int24`, `float32` | no | Audio: come sono scritti i campioni |
| `hash` | 6 | testo | no | L'impronta BLAKE3 del file: 64 cifre esadecimali |

### `resource.remove`

Dichiara che un file non è più del progetto; il file resta.

Rifiuti propri: `in_use` se una clip la suona.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `resource` | 1 | `res_…` | sì | La risorsa |

## Comandi: le clip

### `clip.add`

Mette un pezzo di una risorsa su una traccia. Crea una clip: la risposta ne porta l'identificativo.

Rifiuti propri: `not_allowed` se il pezzo esce dalla risorsa, se le dissolvenze superano la lunghezza, se la risorsa non è di ciò che la traccia porta.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `track` | 1 | `trk_…` | sì | La traccia |
| `resource` | 2 | `res_…` | sì | La risorsa |
| `at` | 3 | intero, da 0 | sì | Dove comincia, sull'orologio della traccia |
| `offset` | 4 | intero, da 0 | no | Da dove nella risorsa comincia; 0 se manca |
| `length` | 5 | intero, da 0 | no | Quanto della risorsa; fino alla fine se manca |
| `gain` | 6 | intero, da -144000 a 24000 | no | Il guadagno; 0 se manca |
| `fade_in` | 7 | intero, da 0 | no | Lunghezza della dissolvenza in entrata; 0 se manca |
| `fade_out` | 8 | intero, da 0 | no | Lunghezza della dissolvenza in uscita; 0 se manca |
| `muted` | 9 | vero o falso | no | Se è muta |

### `clip.remove`

Toglie una clip; la sua risorsa resta.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |

### `clip.move`

Sposta una clip nel tempo, o su un'altra traccia con lo stesso orologio.

Rifiuti propri: `bad_argument` se mancano `at` e `track`, o se la traccia è sull'altro orologio.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `at` | 2 | intero, da 0 | no | Dove comincia; dov'è se manca |
| `track` | 3 | `trk_…` | no | La traccia; quella su cui è se manca |

### `clip.trim`

Cambia quale pezzo della risorsa suona una clip; ciò che manca resta com'è.

Rifiuti propri: `bad_argument` se mancano tutti e tre; `not_allowed` come `clip.add`.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `at` | 2 | intero, da 0 | no | Dove comincia, sull'orologio della traccia |
| `offset` | 3 | intero, da 0 | no | Da dove nella risorsa comincia |
| `length` | 4 | intero, da 0 | no | Quanto della risorsa |

### `clip.gain`

Imposta il guadagno di una clip.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `gain` | 2 | intero, da -144000 a 24000 | sì | Il guadagno |

### `clip.fade`

Imposta le dissolvenze di una clip; ciò che manca resta com'è.

Rifiuti propri: `bad_argument` se mancano entrambe; `not_allowed` se superano la lunghezza.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `fade_in` | 2 | intero, da 0 | no | Lunghezza della dissolvenza in entrata |
| `fade_out` | 3 | intero, da 0 | no | Lunghezza della dissolvenza in uscita |

### `clip.mute`

Rende muta una clip, o la fa suonare di nuovo.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `muted` | 2 | vero o falso | sì | Se è muta |

### `clip.split`

Taglia una clip in due; la risposta nomina la seconda. Crea una clip: la risposta ne porta l'identificativo.

Rifiuti propri: `bad_argument` se `at` non è dentro la clip.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `clip` | 1 | `clp_…` | sì | La clip |
| `at` | 2 | intero, da 0 | sì | Dove, sull'orologio della traccia: dentro la clip |

## Comandi: il tempo

### `tempo.set`

Imposta il tempo da un tick in poi.

Rifiuti propri: `bad_argument` se non c'è esattamente uno tra `ns_per_quarter` e `millibpm`; `bad_time` per un tempo fuori dai limiti (da 20 ms a 20 s per quarto).

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `at` | 1 | intero, da 0 | sì | Il tick |
| `ns_per_quarter` | 2 | intero, da 0 | no | Nanosecondi per quarto |
| `millibpm` | 3 | intero, da 0 | no | Oppure: millesimi di quarto al minuto (120 000 è 120 al minuto) |

### `tempo.remove`

Toglie un cambio di tempo; non quello al tick 0.

Rifiuti propri: `bad_time` se al tick non c'è un cambio, o è il tick 0.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `at` | 1 | intero, da 0 | sì | Il tick |

## Comandi: la metrica

### `meter.set`

Imposta la metrica da un tick in poi, dove comincia una battuta.

Rifiuti propri: `bad_time` se al tick non comincia una battuta, o l'unità non è una potenza di due.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `at` | 1 | intero, da 0 | sì | Il tick |
| `beats` | 2 | intero, da 1 a 64 | sì | Movimenti per battuta |
| `unit` | 3 | intero, da 1 a 64 | sì | La nota che vale un movimento: 4 è un quarto |

### `meter.remove`

Toglie un cambio di metrica; non quello al tick 0.

Rifiuti propri: `bad_time` se al tick non c'è un cambio, o è il tick 0.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `at` | 1 | intero, da 0 | sì | Il tick |

## Comandi: la cronologia

### `history.undo`

Annulla l'ultimo cambiamento non annullato.

Rifiuti propri: `nothing_to_undo`; `busy` con una transazione aperta.

### `history.redo`

Rifà l'ultimo cambiamento annullato.

Rifiuti propri: `nothing_to_redo`; `busy` con una transazione aperta.

### `history.mark`

Lascia un segno con un nome nella cronologia.

Rifiuti propri: `busy` con una transazione aperta.

| Argomento | N. | Tipo | Serve | Che cosa |
| --- | --- | --- | --- | --- |
| `name` | 1 | testo | sì | Il nome del segno |

## Comandi: le transazioni

### `txn.begin`

Apre una transazione: i comandi che la nominano sono un cambiamento solo. Crea una transazione: la risposta ne porta l'identificativo.

Rifiuti propri: `busy` se una transazione è già aperta.

### `txn.commit`

Chiude la transazione e tiene ciò che ha fatto.

Rifiuti propri: `no_transaction`.

### `txn.abort`

Chiude la transazione e non tiene nulla.

Rifiuti propri: `no_transaction`.
