# ADR 0029 — Il journal del progetto

- **Stato**: accettata dall'utente (domande D-12, D-13, D-34 e D-35, decise il 2 dicembre 2026). I numeri di D-35 si confermano dopo la misura di P2.5.
- **Data**: 6 dicembre 2026
- **Origine**: prompt della Fase 2; specifica 2.6 del [documento 0](../00-revisione-specifiche-fase0.md); rischi K-12 e K-34; [ADR 0004](0004-partizioni-dei-dati.md); misure del [raccordo P2.0](../fasi/fase-2/P2.0-raccordo.md).

## Contesto

Il journal è ciò che rende vero «salvataggio continuo, annullamento che sopravvive alla chiusura, recupero dopo un crash». È anche il formato che dura di più: un errore qui costa una migrazione di ogni progetto esistente.

Sta nella home cifrata (immagine LUKS2 su loop). Lì una `fdatasync` costa 4,6–5 ms su spazio già scritto o riservato _(misurato in P2.0b; nella Fase 0, 10–13 ms su un file che cresce)_.

## Decisione

1. **Il journal è la verità; `manifest.json` è la porta d'ingresso.** Il manifest si riscrive solo ai punti di ripristino, in modo atomico.
2. **Ogni record ha il comando e le modifiche primitive** al modello, con valore vecchio e nuovo. All'apertura si applicano le modifiche, non si rieseguono i comandi.
3. **Una transazione è un record solo.**
4. **Tipi di record**: `COMMIT`, `CHECKPOINT`, `SESSION`, `MARK`, e `TAKE` (una take è cominciata, è arrivata a questa lunghezza, è finita).
5. **Codifica CBOR**, con `minicbor` e la codifica di ogni tipo scritta a mano. **Le chiavi delle mappe sono numeri interi assegnati una volta e mai riusati.** La resa in JSON usa i nomi.
6. **Ogni record porta l'impronta BLAKE3 del precedente** (16 byte), da subito.
7. **I segmenti nascono di 64 MiB già scritti**, prima di servire; uno di scorta è sempre pronto. Un segmento usato non si cancella: è l'annullamento persistente.
8. **Il recupero** scorre il segmento e si ferma al primo record che non torna: lunghezza impossibile, CRC sbagliato, o impronta che non continua quella del record prima.
9. **Quanto si può perdere** (dichiarazione di partenza): al più 100 ms di comandi; sincronizzazione immediata all'inizio e alla fine di una registrazione.
10. **I punti di ripristino** (il modello intero) ogni 1000 revisioni o alla chiusura, non compressi.

## Precisazioni dell'8 dicembre 2026 (P2.2c)

Scrivendo il codice sono servite tre scelte che la decisione non conteneva. **Confermate dall'utente l'8 dicembre 2026**; la forma su disco è in [formato-del-journal.md](../fasi/fase-2/formato-del-journal.md).

1. **Ogni segmento comincia con un record `CHECKPOINT`**, e a ogni punto di ripristino si passa a un segmento nuovo. Aprire un progetto è sempre: l'ultimo segmento buono, il file che il suo primo record nomina, i record che seguono.
2. **Un segmento chiuso viene tagliato a ciò che contiene** (punto 7: «non si cancella» resta vero). Di 64 MiB già scritti è solo il segmento in uso, e la scorta.
3. **L'impronta di un record copre anche il suo tipo e la sua revisione** (punto 6), non solo l'impronta precedente e il corpo.

E una regola del recupero (punto 8): un segmento che l'apertura non sa leggere viene **spostato** in `journal/aside/`, mai cancellato.

## Precisazioni del 9 dicembre 2026 (P2.2d)

**Confermate dall'utente il 9 dicembre 2026.** L'elenco dei comandi è in [comandi.md](../fasi/fase-2/comandi.md).

1. **Le modifiche del punto 2 si trovano confrontando il progetto di prima con quello di dopo**; il comando non le dichiara. Un comando non può dimenticarne una.
2. **Una modifica è di uno di dieci generi**: nome, tempo, metrica, testa di una traccia, testa di un bus, ordine delle tracce, ordine dei bus, una clip, una curva, una risorsa.
3. **Una modifica si applica solo se la cosa è come la modifica dice che era.** All'apertura, un record che non combacia ferma il recupero in quel punto.
4. **Un comando che non cambia nulla non scrive un record.**

## Precisazioni del 9 dicembre 2026 (P2.2e)

**Confermate dall'utente il 9 dicembre 2026.**

1. **La risposta a un comando parte quando il record è scritto, non quando è sicuro** (punto 9: sincronizzazione a gruppi entro 100 ms). Che è sul disco lo dice un evento a parte. Chi vuole il contrario avvia la sessione con `--sync-ms 0`.
2. **Il punto di ripristino si fa sul thread dei comandi**: la sessione non risponde finché non è fatto (20–35 ms sul PC di sviluppo). Un altro thread prepara solo il segmento di scorta, che è la parte lenta. Alla chiusura non se ne prepara uno.
3. **Un record che non entra nel segmento** va nel segmento nuovo, dopo il punto di ripristino che lo contiene già, con la stessa revisione; all'apertura non si riapplica. Un punto di ripristino si fa anche quando al segmento restano meno di 16 MiB.
4. **Il record `SESSION`** dice che il progetto è stato aperto o chiuso, da quale programma e quando.

## Precisazioni del 9 dicembre 2026 (P2.2f)

**Confermate dall'utente il 9 dicembre 2026.**

1. **Il journal si può leggere senza aprire il progetto** (`dawos-ctl log`): sola lettura, senza blocco, anche con la sessione al lavoro. Un record a metà è la fine della lettura, e viene detto.
2. **La prova della caduta è in due gradi**: il kernel riavviato all'istante senza sincronizzare (cinque giri, automatici) e la corrente tolta a mano (due giri). Solo il secondo prova il disco.

## Precisazioni del 9 dicembre 2026 (P2.3a)

**Da confermare dall'utente.** Misura che le motiva: sul 285K un punto di ripristino fermava la sessione per 60–130 ms (P2.2f).

1. **Il punto di ripristino periodico lo fa un altro thread.** Il thread dei comandi non aspetta mai il disco per un punto di ripristino: ne chiede l'inizio, continua a scrivere nel segmento che ha, e quando il nuovo è pronto ci passa. Restano sul thread dei comandi il punto di ripristino della chiusura e quello di un segmento che si riempie prima che l'altro thread abbia finito.
2. **Il segmento nuovo nasce senza nome di segmento** (`journal/next.tmp`): chi apre non lo vede. I record scritti mentre veniva preparato stanno nel segmento vecchio, e vengono **riscritti nel nuovo** dopo il suo punto di ripristino. Solo allora il nuovo prende il suo nome, e il vecchio viene tagliato dov'era alla revisione del punto di ripristino.
3. **Ciò che è scritto in un segmento senza nome non è dichiarato sicuro**, qualunque cosa il disco dica dei suoi byte. Per la durata di quattro sincronizzazioni, una volta ogni mille revisioni, la notizia «sicuro» aspetta.
4. **Una regola di lettura in più**: se la macchina si ferma tra il nome e il taglio, il segmento vecchio contiene record che stanno anche nel nuovo. Un record con revisione oltre il punto di ripristino del segmento successivo non conta per la cronologia.

## Alternative scartate

- **Solo i comandi, rieseguiti all'apertura**: compatto, ma lega per sempre la lettura alla logica dei comandi di allora.
- **`serde` e le sue macro**: meno codice, ma il formato su disco lo deciderebbe il nome di un campo nel sorgente.
- **Chiavi come stringhe**: leggibili, ma più grandi, e un nome cambiato cambierebbe il formato.
- **Rimandare l'impronta**: il campo vuoto oggi vorrebbe dire una versione nuova del formato domani; e l'impronta serve già al recupero nei segmenti riusati.
- **Comprimere i punti di ripristino**: una libreria C in più per risparmiare spazio che oggi non manca.

## Conseguenze

- Tre dipendenze entrano per il journal: `minicbor` e `blake3` (e `io-uring` per il disco, ADR 0028).
- Ogni tipo del modello ha la sua codifica scritta e provata a mano: più codice, e una prova per tipo che legge ciò che ha scritto.
- Il criterio 5 della fase («il manifest rigiocato è identico all'originale») si prova applicando le modifiche da un progetto vuoto.
- **Con un lettore ingordo sul disco una scrittura del journal può aspettare un secondo** (P2.0b): il journal dipende dalla regola dell'ADR 0028 sul tetto delle letture.

## Quando si riapre

- Se la misura di P2.2 mostra che 100 ms di raggruppamento non reggono, o che la sincronizzazione costa più di quanto misurato nel raccordo.
- Se un progetto reale produce un journal che cresce troppo in fretta: allora la compattazione, che oggi è solo un comando esplicito previsto.
- Alla prima modifica incompatibile del formato: serve una regola di migrazione, che oggi non c'è.
