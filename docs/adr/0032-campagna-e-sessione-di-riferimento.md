# ADR 0032 — La campagna della Fase 2 e la sessione di riferimento sul disco

- **Stato**: accettata dall'utente (domande D-31, D-32 e D-37, decise il 2 dicembre 2026).
- **Data**: 6 dicembre 2026
- **Origine**: prompt della Fase 2 (criteri 1, 2, 3 e 9); [ADR 0011](0011-r04-carico-sintetico.md); [ADR 0004](0004-partizioni-dei-dati.md); misure del [raccordo P2.0](../fasi/fase-2/P2.0-raccordo.md).

## Contesto

Il criterio 1 chiede la sessione di riferimento per 24 ore sotto il carico della campagna, con non più del 60 % del dominio live e del 75 % di quello anticipativo. Nelle fasi precedenti la campagna caricava tutti i core non live, compresi quelli (0–3 e 8–15) che ora fanno il calcolo anticipativo. E R-04 non dice come è fatta la sessione sul disco.

## Decisione

1. **La campagna carica solo i domini `system` e `io`** (core 16–23): disco, rete, memoria, raffiche. Il dominio anticipativo lo carica la sessione di riferimento, ed è lì che si misura il 75 %.
2. **Il disco della campagna resta com'è**: un file sulla partizione `shared`, sullo stesso disco fisico della home.
3. **La sessione sul disco**: 256 tracce **stereo**, in **virgola mobile a 32 bit**, a 96 kHz, in un ciclo di **cinque minuti** (55 GiB); 197 MB al secondo letti.
4. **Il contenuto**: rumore con un seme per traccia, più il conteggio di P1.5 su una traccia che esce verso il cavo.
5. **Le 16 tracce live** sono otto coppie di ingressi veri della scheda.
6. **I progetti stanno nella home cifrata** da subito: un'immagine LUKS2 su loop sulla partizione `homes`, con dm-crypt senza code di lavoro e XFS con `reflink`. Finché non c'è `systemd-homed` è un'immagine di prova di 250 GiB, con la chiave generata sulla macchina e tenuta sulla partizione `state`.
7. **La variante a 192 kHz si misura senza congelare tracce**; se non regge, il rapporto dice quanto manca e dove.

## Alternative scartate

- **La campagna come prima, e il 75 % «al netto»**: il carico toglie tempo ai thread anticipativi; al netto non esiste.
- **Tracce mono, o un ciclo di un minuto**: meno disco, ma l'ADR 0011 definisce il costo per coppia di campioni, e il ritorno all'inizio 288 volte in 24 ore è parte della prova.
- **Silenzio nei file**: i filtri del carico lavorerebbero su zeri.
- **Una parola d'ordine o il TPM per la home di prova**: le misure non partirebbero da sole, o si anticiperebbe la Fase 6.

## Conseguenze

- La macchina è meno «piena» che nelle campagne precedenti: i numeri di potenza e temperatura non si confrontano con quelli delle fasi 0 e 1.
- **La chiave della home sta in chiaro accanto ai dati**: non protegge nulla. La home di prova misura il costo della cifratura, non la sua sicurezza.
- Una delle sedici tracce registrate è stereo, perché un file superi i 4 GiB in due ore (criterio 3).

## Quando si riapre

- Se la campagna così non disturba abbastanza: allora un carico dichiarato anche sul dominio anticipativo, con una soglia sua.
- Con `systemd-homed` (Fase 6): la home vera prende il posto di quella di prova.
