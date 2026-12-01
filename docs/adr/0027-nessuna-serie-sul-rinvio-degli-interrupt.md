# ADR 0027 — La serie sul rinvio degli interrupt tra core non si adotta

- **Stato**: accettata dall'utente il 28 novembre 2026. Le misure sono nel sottopasso P1.9a della [guida](../fasi/fase-1/P1.9-il-kernel.md); i rimedi che ne vengono nel sottopasso P1.9b.
- **Data**: 28 novembre 2026
- **Origine**: domanda Q-13 del documento 0 («patch al kernel per i core live?»), punti aperti A-49, A-75 e A-76, criterio 8 della [Fase 1](../fasi/fase-1/00-piano-della-fase-1.md); [ADR 0021](0021-core-live-senza-kernel.md) per ciò che un core live non deve fare nel calcolo; [ADR 0007](0007-versioni-buildroot-e-kernel.md) per la regola sulle patch fuori albero.

## Contesto

L'ADR 0021 vuole che nella fase di calcolo un core live non entri nel kernel. Le chiamate di sistema il motore le ferma da sé, e sono zero. Restano gli ingressi non richiesti: un altro processore chiede a un core live di eseguire una funzione del kernel.

Per quelli il progetto aveva una risposta candidata: portare nel kernel di dawOS una serie di patch non accolta a monte, che rinvia alcune di quelle richieste al prossimo ingresso volontario del core nel kernel (versione 9, maggio 2026, su 7.1-rc1). Chiede l'isolamento delle tabelle delle pagine acceso (`pti=on`) su tutti i core, con un costo su ogni ingresso nel kernel, su un processore che non ne ha bisogno _(dalla lettura di maggio; non riverificata alla versione di oggi)_.

Il sottopasso P1.9a ha misurato da dove vengono gli ingressi: due ore sotto il carico della campagna, con lo scambio del grafo, guardando il lato di chi manda (`tools/live-callers.sh`, evento `csd:csd_queue_cpu` con la pila del kernel).

| Funzione sui core live | Chi la chiede | Perché | Quante |
| --- | --- | --- | --- |
| `__bpf_arch_ibpb` | `sshd-auth` | Un filtro di chiamate di sistema (BPF classico) a ogni connessione SSH; il kernel, su questo processore, fa dimenticare a tutti le previsioni dei salti | Zero in due ore, con il traffico della campagna su una connessione sola. 116 all'ora nel calcolo con tre connessioni a ogni giro |
| `do_sync_core` | `fio`, e un lavoratore del kernel per conto suo | `io_uring`: un interruttore statico acceso al primo anello della macchina e spento, un secondo dopo, all'ultimo | Tre alla volta, due volte ogni dieci minuti: 36 per core all'ora |
| `flush_tlb_func` | Il thread principale di `dawos-engine` | La libreria C restituisce al sistema la cima del mucchio (`brk`) | Tre volte l'ora, agli stessi secondi in due ore diverse |

Altri fatti misurati:

- ogni ingresso fa perdere al calcolo **al più 2 µs**, su un margine di 780 µs nel caso più carico misurato;
- **a macchina ferma, senza connessioni, sono zero** in 480 000 cicli (P1.8f);
- la serie rinvierebbe `do_sync_core` e le pulizie della TLB **del kernel**. Non `__bpf_arch_ibpb`, e non `flush_tlb_func` per la memoria di un processo _(dalla lettura di maggio)_.

## Decisione

1. **La serie non si porta nel kernel di dawOS**, in questa fase. Il kernel resta quello a monte con una patch sola, quella dell'[ADR 0026](0026-driver-audio-di-serie-con-iso-asap.md).
2. **`pti` resta spento.**
3. **Gli ingressi si tolgono alla fonte**, dove la fonte è nostra:
   - **il motore non restituisce memoria** al sistema finché gira (A-75): la libreria C riceve l'ordine all'avvio;
   - **chi usa `io_uring` tiene un anello aperto finché lavora**: la campagna da subito, la DAW dalla Fase 2 se lo userà per lo streaming dal disco. Finché esiste un anello, l'interruttore non si muove, nemmeno per gli altri programmi;
   - **durante una misura non si aprono connessioni SSH**: il traffico di rete della campagna passa da una connessione sola (A-76).
4. **Ciò che resta si conta e si nomina.** Il rapporto del motore elenca gli ingressi nel calcolo per tipo; `tools/live-callers.sh` dice chi li manda. Un ingresso di un tipo nuovo, in una campagna, è un fatto da spiegare prima di accettarlo.

La domanda Q-13 è chiusa con «no». Il criterio 8 della fase chiede, per Q-13, l'esito della prova scritto, e non l'adozione: è raggiunto.

## Alternative scartate

- **Stimare comunque il riporto** della serie da 7.1 a 6.18: avrebbe dato la decisione sulla versione di oggi della serie invece che sulla lettura di maggio, ma per rinviare gli ingressi provocati da uno strumento di misura, due microsecondi l'uno.
- **Rimandare la decisione alla campagna di 24 ore**: lascerebbe aperto il criterio 8 senza un dato in più che oggi manchi. Se nella campagna compare un ingresso che non è dei tre, questo ADR dice che cosa fare (vedi «Quando si riapre»).
- **Togliere il filtro a `sshd`, o la pulizia dei predittori al kernel**: sono due difese. Non si tolgono per due microsecondi.

## Conseguenze

- **Una connessione SSH a una macchina che sta registrando costa due microsecondi a ogni core live.** Va saputo, non corretto. Lo stesso vale per qualunque programma che installi un filtro di chiamate di sistema: un servizio di sistema che parte, per esempio.
- **Il primo anello `io_uring` della macchina e l'ultimo costano una riscrittura del codice del kernel**, e così ogni altra cosa che giri un interruttore statico: accendere un punto di tracciamento, scrivere certi valori in `/proc/sys`. Ciò che fa riscrivere al kernel il proprio codice si fa prima che l'audio parta (regola 8 del quaderno); `dawos-tune` lo fa all'avvio.
- **Il motore tiene la memoria che ha usato nel momento di massimo**, fino alla fine. Chiede ciò che gli serve all'avvio e un grafo alla volta dopo: il prezzo è piccolo e noto.
- **La campagna cambia**: un anello tenuto aperto, il traffico su una connessione. I suoi numeri di ingressi non si confrontano più con quelli delle campagne precedenti, ed è scritto.
- **Nessun lavoro sul kernel**, e nessuna patch in più da riportare a ogni LTS.

## Quando si riapre

- Se in una campagna, tolte le tre cause, restano ingressi nel calcolo che vengono dal kernel in sé, e pesano: allora la stima del riporto si fa, con quel dato.
- Se la serie viene accolta a monte e arriva in una LTS che dawOS adotta: la si ha senza riporto, e si misura il costo di `pti=on` prima di accenderla.
- Se un requisito futuro (plugin in un altro processo, Fase 4) porta sui core live programmi che non controlliamo e che restituiscono memoria o installano filtri mentre l'audio gira.

## Nota del 1° dicembre 2026: un quarto tipo, del kernel

La campagna di 24 ore ([P1.10b](../fasi/fase-1/P1.10-la-campagna.md)) ha mostrato un ingresso che non è dei tre: `do_flush_tlb_all`, mandato da un lavoratore del kernel quando restituisce le zone della propria memoria virtuale liberate e tenute da parte (`drain_vmap_area_work`, `__purge_vmap_area_lazy`). Sei volte in 24 ore, tre nel calcolo; il passo più lungo con un ingresso dentro 2,06 µs, su un margine di 781.

È il caso del primo punto qui sopra: un ingresso che viene dal kernel in sé. **Non pesa, e la decisione resta.** Due cose vanno però scritte:

- è proprio il genere di chiamata che la serie rinvierebbe: se un giorno pesasse, la serie tornerebbe una risposta;
- che cosa riempie quella riserva, e se lo si può evitare alla fonte come per gli altri tre, non è misurato (punto aperto A-78).
