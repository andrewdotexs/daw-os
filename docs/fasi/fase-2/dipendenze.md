# Fase 2 — Dipendenze esterne

La regola è quella della Fase 1 (domanda D-18): ogni crate esterno si approva uno per uno, con la versione e il motivo, e si scrive qui. La versione è fissata in `crates/Cargo.toml` con il segno di uguale, `crates/Cargo.lock` ne tiene la somma di controllo, i sorgenti stanno in `crates/vendor` (fuori dal repository: li scarica `make engine-vendor`). Le dipendenze della Fase 1 restano dove sono, alle stesse versioni: [dipendenze della Fase 1](../fase-1/dipendenze.md).

Il compilatore è lo stesso: Rust 1.88.0, quello di Buildroot 2026.02.3.

## I crate approvati

Approvati dall'utente il 2 dicembre 2026 (domande della Fase 2). Le colonne «porta con sé» e «licenza» sono ciò che ho letto il 6 dicembre nei sorgenti scaricati _(verificato)_.

| Crate | Versione | Licenza | Dove si usa | Opzioni | Porta con sé |
| --- | --- | --- | --- | --- | --- |
| `minicbor` | 2.3.1 | BlueOak-1.0.0 | `dawos-codec`, modulo `cbor` | Senza quelle predefinite; solo `alloc` (serve a saltare un valore che contiene liste e mappe). Niente macro `derive` | **Nulla** |
| `blake3` | 1.8.9 | CC0-1.0, oppure Apache-2.0 | `dawos-codec`, modulo `chain` | Senza quelle predefinite; `pure`: solo codice Rust, nessun file in C o in assembler da compilare | Quattro crate, più uno per costruirla: tabella sotto |
| `io-uring` | 0.7.17 | — | `dawos-disk` | — | **Non ancora entrato**: arriva con P2.4, e lì si verifica |

### Ciò che `blake3` porta con sé

Nel piano avevo scritto «da verificare» accanto a `minicbor`; non l'avevo scritto accanto a `blake3`, ed è lei che porta compagnia. Sono crate piccoli e diffusi, ma la regola dice uno per uno: te li ho proposti nella consegna di P2.2a, e **l'utente li ha approvati il 7 dicembre 2026**.

| Crate | Versione | Licenza | Righe | A che cosa serve dentro `blake3` |
| --- | --- | --- | --- | --- |
| `arrayvec` | 0.7.9 | MIT oppure Apache-2.0 | 2448 | Vettori di lunghezza fissa senza allocare: lo stato dell'albero dell'impronta |
| `constant_time_eq` | 0.6.2 | CC0-1.0, MIT-0 oppure Apache-2.0 | 1142 | Confrontare due impronte in un tempo che non dipende da dove differiscono. A noi non serve (le nostre impronte non sono un segreto), ma `blake3` lo usa per il suo tipo `Hash` |
| `cpufeatures` | 0.3.1 | MIT oppure Apache-2.0 | 589 | Chiedere al processore quali istruzioni ha (SSE 4.1, AVX2), una volta |
| `cfg-if` | 1.0.5 | MIT oppure Apache-2.0 | — | Già nel repository dalla Fase 1 |
| `rustversion` | 1.0.23 | MIT oppure Apache-2.0 | 1029 | Solo per costruire `constant_time_eq`: una macro che chiede la versione del compilatore. Non finisce nel programma |
| `cc` | 1.11.3 | MIT oppure Apache-2.0 | — | Solo per costruire; già nel repository dalla Fase 1, alla stessa versione. Con l'opzione `pure` non compila nulla |

I sorgenti in `crates/vendor` passano da 9,2 a 11,8 MiB _(verificato)_.

Due cose da sapere:

- **La licenza di `minicbor` è la Blue Oak Model License 1.0.0**: permissiva (uso, modifica e ridistribuzione liberi, con l'obbligo di accompagnare il testo della licenza), meno nota di MIT e Apache. È la prima del repository che non sia una di quelle due. Per un'immagine che un giorno si distribuisce va nell'elenco delle licenze insieme alle altre; non pone condizioni in più.
- **`blake3` con `pure` usa comunque le istruzioni vettoriali del processore**, scritte in Rust: 2649 MiB/s su un core di questa macchina di sviluppo _(verificato, un solo giro su 64 MiB)_. Il codice `unsafe` è il suo, non il nostro: `dawos-codec` ha `#![forbid(unsafe_code)]`.

## Che cosa è scritto a mano, e perché

| Bisogno | Dove | Righe (prove comprese) | Perché non un crate |
| --- | --- | --- | --- |
| CRC32C dei record | `dawos-codec/src/crc.rs` | 108 | Una tabella e un ciclo. Vedi sotto: non è l'istruzione del processore prevista dal piano |
| UUID versione 7 e la forma `trk_…` | `dawos-codec/src/id.rs` | 414 | Il crate `uuid` porterebbe `getrandom` e, per la versione 7, altro ancora. Il caso viene da `/dev/urandom`, aperto una volta |
| JSON del manifest e di `dawos-ctl` | `dawos-codec/src/json.rs` | 546 | `serde_json` porta `serde`, le sue macro e una decina di crate. Qui servono oggetti, liste, testi e numeri interi |
| La disciplina delle mappe CBOR | `dawos-codec/src/cbor.rs` | 407 | È nostra: chiavi numeriche in ordine, lunghezze dichiarate, chiavi sconosciute saltate |

### Due scostamenti dal piano

- **Il CRC32C non usa l'istruzione del processore.** Il piano diceva «a mano, con l'istruzione SSE 4.2, in `dawos-rt::sys`: venti righe». Quell'istruzione chiede `unsafe`, e l'avrebbe messa in `dawos-rt`, da cui `dawos-codec` non ha altro motivo di dipendere. La versione a tabella fa 353 MiB/s qui _(verificato)_; un record del journal è di poche centinaia di byte e il suo CRC costa meno di un microsecondo. **Si riapre** se un giorno si calcola un CRC su blocchi grandi (per ora no: l'impronta dei file audio è BLAKE3).
- **L'UUID non ha 74 bit di caso ma 62, più un contatore di 12.** Il piano diceva «48 bit di tempo e 74 di caso». Con il solo caso, due identificativi creati nello stesso millisecondo non sono in ordine tra loro; il contatore (metodo 1 dell'RFC 9562) li ordina, e l'ordine degli identificativi resta quello di creazione anche se l'orologio della macchina torna indietro. 62 bit di caso per millisecondo bastano di gran lunga a non incontrarsi tra due macchine.

## Che cosa non è entrato

Come nel piano: nessun `serde`, nessun esecutore asincrono, nessuna compressione dei punti di ripristino (`zstd` rimandata), BWF, RF64 e file MIDI scritti a mano quando serviranno.
