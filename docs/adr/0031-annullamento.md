# ADR 0031 — L'annullamento

- **Stato**: accettata dall'utente (domande D-21 e D-33, decise il 2 dicembre 2026).
- **Data**: 6 dicembre 2026
- **Origine**: prompt della Fase 2 (criterio 5: annullamento e ripristino oltre la chiusura; ogni comando con il suo autore); specifica 2.2 del [documento 0](../00-revisione-specifiche-fase0.md).

## Decisione

1. **Una cronologia lineare unica**, con l'autore visibile su ogni voce.
2. **Annullare scrive un record nuovo** che cita quello annullato e applica le modifiche inverse. La cronologia non si riscrive mai: per questo sopravvive alla chiusura.
3. **Dopo un annullamento, un comando nuovo chiude il ramo del ripristino.** I record annullati restano nel journal.
4. **Il trasporto non è annullabile** e non entra nella cronologia.
5. **Una registrazione è una voce sola.** Annullarla toglie la clip dal modello; **il file resta**. Un comando esplicito elimina le risorse che nessuna revisione raggiungibile cita.
6. **L'autore lo scrive la sessione**, leggendo dal socket l'utente di sistema di chi chiama; un client non può dichiararsi qualcun altro. L'origine (riga di comando, script…) la dichiara il client.

## Precisazioni del 9 dicembre 2026 (P2.2d)

**Confermate dall'utente il 9 dicembre 2026.**

1. **Una transazione alla volta.** Finché è aperta, un comando che non ne fa parte è rifiutato (`busy`) e va rimandato; cinque secondi di silenzio la chiudono.
2. **Gli identificativi di ciò che un comando crea li fa la sessione**; il client sceglie solo quello del comando.
3. **Togliere un bus non è rifiutato**: ciò che andava a lui non va più da nessuna parte, nello stesso record. Togliere una risorsa che una clip suona è rifiutato.
4. **Annullare e rifare fanno crescere la revisione**, e il record nomina la revisione annullata o rifatta. Dentro una transazione non si annulla.
5. **Tolta una traccia, le risorse registrate su di lei restano** e continuano a nominarla (punto 5: il file resta).

## Precisazioni del 9 dicembre 2026 (P2.2e)

**Confermate dall'utente il 9 dicembre 2026.**

1. **Si annullano almeno le ultime 10 000 revisioni**; le più vecchie si dimenticano (restano nel journal). Alla riapertura la cronologia si rilegge dai segmenti più recenti fino a coprirne altrettante. Senza un tetto, aprire un progetto costava in proporzione a tutta la sua vita: 13 µs per record mai scritto.
2. **L'autore è l'utente che il kernel dice all'altro capo del socket** (punto 6, ora nel codice). La busta che arriva ha un campo autore: non viene letto.
3. **Chiudere il progetto lo può chiedere l'utente della sessione, o l'amministratore.** I comandi li può mandare chiunque possa scrivere sul socket (permessi `0660`).

## Alternative scartate

- **Cronologie separate per autore** e **annullamento selettivo**: utili con l'agente, ma i conflitti tra cronologie sono un problema aperto. Il formato del journal non li impedisce più avanti.
- **Un nome d'autore dichiarato dal client**: è ciò che la specifica vieta.

## Conseguenze

- Finché non ci sono gli utenti (Fase 6), l'autore sarà quasi sempre `root`: va scritto nel rapporto della fase. Una prova lancia il client da un secondo utente di sistema per vedere che l'autore è quello del socket.
- I file delle registrazioni annullate occupano spazio finché non si chiede di eliminarli.

## Quando si riapre

- Con l'agente: rami del progetto e annullamento per autore.
