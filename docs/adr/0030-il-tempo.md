# ADR 0030 — Il tempo: campioni, tick, mappa

- **Stato**: accettata dall'utente (domande D-20 e D-15, decise il 2 dicembre 2026).
- **Data**: 6 dicembre 2026
- **Origine**: prompt della Fase 2 («il modello del tempo»); specifica 2.1 del [documento 0](../00-revisione-specifiche-fase0.md).

## Contesto

Una DAW ha due tempi: quello dei campioni, che il motore conta, e quello musicale, che il musicista vede. Legarli male produce errori che crescono con la lunghezza del brano, e due parti del sistema che non sono d'accordo su dove cade una nota.

## Decisione

1. **Tre orologi**: campioni (intero senza segno a 64 bit, alla frequenza del progetto), tick (intero con segno a 64 bit, **15 360 per quarto**), tempo di sistema (nanosecondi, solo per il MIDI in arrivo e la diagnostica).
2. **Il tempo metronomico si scrive in nanosecondi per quarto**, interi.
3. **La mappa del tempo è un elenco di punti a gradini**: da questo tick in poi, tanti nanosecondi per quarto. Il formato ha già il campo per le rampe; in questa fase non si usano.
4. **La metrica è un elenco a parte** e non entra nella conversione.
5. **La conversione tra tick e campioni è una funzione sola**, in un crate, usata dalla sessione e da chiunque altro: aritmetica tra interi a 128 bit, arrotondamento verso il basso. Ogni punto della mappa porta, calcolata una volta, la sua posizione in campioni e il resto.
6. **Ogni traccia sceglie la sua base**: musicale (le clip stanno a un tick e si spostano se il tempo cambia) o assoluta (stanno a un campione).
7. **Il motore non conosce i tick.** La sessione converte in campioni quando compila il piano o scrive i record; se il tempo cambia, ricompila.
8. **Nel formato dalla Fase 2**: mappa del tempo, automazione dei parametri dei nodi nativi (punti e rampe lineari), ritardo dichiarato da ogni nodo, mandate e bus, take. **Fuori**: corsie di take e la loro composizione, gruppi e VCA, sidechain, congelamento.

## Alternative scartate

- **Virgola mobile**: accumula errori proprio nei brani lunghi.
- **Razionali esatti**: esatti, ma ogni confronto e ogni somma costano, e nel file MIDI non entrano.
- **Tutto in tick, o tutto in campioni**: la prima sposta l'audio registrato quando si cambia il tempo, la seconda tiene ferme le note.
- **Le rampe di tempo da subito**: chiedono un integrale esatto tra interi; va progettato con calma.

## Conseguenze

- Un cambio di tempo ricompila ciò che è musicale: il suo costo entra nei tempi dei comandi (criterio 6).
- L'automazione è la sessione che scrive rampe in campioni, con un anticipo, e il motore che le applica al campione.
- Le quattro voci escluse non hanno posto nel formato: aggiungerle sarà una versione minore, se i lettori ignorano i campi sconosciuti come la specifica chiede.

## Quando si riapre

- Con le rampe di tempo.
- Se la conversione a 128 bit si rivela un costo misurabile nella compilazione della sessione di riferimento.
- Quando una delle voci escluse entra in una fase.

## Precisazione del 7 dicembre 2026 (passo P2.2b)

Il punto 5 dice «arrotondamento verso il basso». Vale per **da tick a campioni**: il campione in cui cade il tick. Per l'inversa, scrivendo le prove si è visto che arrotondare in basso anche lì fa perdere un tick a ogni andata e ritorno (una traccia portata da musicale ad assoluta e indietro si sposta ogni volta).

**Decisione dell'utente**: da campioni a tick è **il primo tick che non cade prima dell'inizio del campione**. Ne viene che:

- andata e ritorno da un tick restituiscono un tick **nello stesso campione**, e un secondo giro non sposta più nulla;
- restituiscono **lo stesso tick** dovunque un tick duri almeno un campione: sotto i 172 quarti al minuto a 44,1 kHz, 187 a 48 kHz, 375 a 96 kHz, 750 a 192 kHz.

Scartate: in basso anche l'inversa (alla lettera, ma scivola); al tick più vicino (mezzo tick d'errore invece di uno, ma senza garanzia sul ritorno).

Altre due cose fissate dal codice: il tempo sta tra 3 e 3000 quarti al minuto (da 20 ms a 20 s per quarto), e un punto della mappa così lontano che il suo campione non entra in 64 bit è un errore, non un numero sbagliato.
