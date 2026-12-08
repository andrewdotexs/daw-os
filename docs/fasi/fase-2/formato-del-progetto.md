# Fase 2 — Il formato del progetto: il registro dei numeri

Ogni cosa scritta nel journal o in un punto di ripristino è una mappa CBOR con chiavi numeriche (decisione D-12, regole in `crates/dawos-codec/src/cbor.rs`). Questo documento è **il registro di quei numeri**.

Tre regole, che valgono per sempre:

1. **Un numero, una volta dato a un campo, è suo.** Un campo che non si usa più tiene il suo numero, segnato qui come «ritirato». Un campo nuovo prende un numero mai usato.
2. **Un campo al valore che ha quando manca non si scrive.** La colonna «Se manca» dice quel valore. Un campo senza valore di assenza è obbligatorio.
3. **Una scelta tra tipi è un numero, e un numero sconosciuto è un errore.** Un campo sconosciuto si salta; un _tipo_ sconosciuto (un orologio, una forma di curva, un genere di risorsa) no: un programma che non sa che cosa sia non può far finta di nulla.

Come questi byte stanno nei file del journal (segmenti, record, punti di ripristino, manifest) è in [formato-del-journal.md](formato-del-journal.md).

Il codice è `crates/dawos-model/src/codec.rs`. Una prova (`the_bytes_of_a_known_project_do_not_change`) fallisce se i byte di un progetto noto cambiano: chi tocca il formato se ne accorge prima di consegnare.

**Forma attuale: 1.** Stato: in costruzione fino alla chiusura di P2.2; da allora ogni cambiamento segue le regole qui sopra.

Gli identificativi sono scritti come 16 byte (UUID versione 7), senza prefisso: che cosa nominano lo dice il campo. I tempi sono tick o campioni interi; i guadagni millesimi di decibel; il pan millesimi, da −1000 (sinistra) a 1000 (destra).

## Progetto

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Forma | Intero | Obbligatorio, e per primo |
| 2 | Identificativo | 16 byte | Obbligatorio |
| 3 | Nome | Testo, 1–255 byte | Obbligatorio |
| 4 | Frequenza, in campioni al secondo | Intero: 44 100, 48 000, 88 200, 96 000, 176 400, 192 000 | Obbligatorio |
| 5 | Mappa del tempo | Lista di punti di tempo | Obbligatorio; il primo punto è al tick 0 |
| 6 | Metrica | Lista di punti di metrica | Obbligatorio; il primo punto è al tick 0 |
| 7 | Tracce, nell'ordine in cui si mostrano | Lista di tracce | Nessuna |
| 8 | Bus, nell'ordine in cui si mostrano | Lista di bus | Nessuno |
| 9 | Risorse, in ordine di identificativo | Lista di risorse | Nessuna |

## Punto di tempo

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Tick | Intero, da 0 | Obbligatorio |
| 2 | Nanosecondi per quarto | Intero, da 20 000 000 a 20 000 000 000 | Obbligatorio |
| 3 | Come va al punto dopo | Intero: 0 a gradino | A gradino. Riservato alle rampe (ADR 0030): ogni altro valore è rifiutato |

## Punto di metrica

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Tick | Intero, da 0, all'inizio di una battuta | Obbligatorio |
| 2 | Movimenti per battuta | Intero, 1–64 | Obbligatorio |
| 3 | La figura che vale un movimento | Intero: 1, 2, 4, 8, 16, 32, 64 | Obbligatorio |

## Traccia

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Identificativo | 16 byte | Obbligatorio |
| 2 | Nome | Testo | Obbligatorio |
| 3 | Che cosa porta | Intero: 0 audio, 1 MIDI | Obbligatorio |
| 4 | Canali | Intero: 1 o 2 | Obbligatorio |
| 5 | Base dei tempi | Intero: 0 musicale, 1 assoluta | Obbligatorio |
| 6 | Ingresso | Ingresso | Nessuno |
| 7 | Uscita | Uscita | Nessuna |
| 8 | Armata | Vero o falso | Falso |
| 9 | Live | Vero o falso | Falso |
| 10 | Striscia | Striscia | Guadagno 0, centro, non muta |
| 11 | Mandate | Lista di mandate | Nessuna |
| 12 | Nodi, nell'ordine in cui il segnale li attraversa | Lista di nodi | Nessuno |
| 13 | Clip, in ordine di posizione e poi di identificativo | Lista di clip | Nessuna |
| 14 | Curve, in ordine di bersaglio | Lista di curve | Nessuna |

## Bus

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Identificativo | 16 byte | Obbligatorio |
| 2 | Nome | Testo | Obbligatorio |
| 3 | Canali | Intero: 1 o 2 | Obbligatorio |
| 4 | Base dei tempi delle sue curve | Intero: 0 musicale, 1 assoluta | Obbligatorio |
| 5 | Uscita | Uscita | Nessuna |
| 6 | È il bus dell'assistente (S-07) | Vero o falso | Falso |
| 7 | Striscia | Striscia | Guadagno 0, centro, non muto |
| 8 | Mandate | Lista di mandate | Nessuna |
| 9 | Nodi | Lista di nodi | Nessuno |
| 10 | Curve | Lista di curve | Nessuna |

## Le parti di tracce e bus

### Posizione

Uno e uno solo dei due campi.

| N. | Campo | Tipo |
| --- | --- | --- |
| 1 | Tick | Intero, da 0 |
| 2 | Campioni | Intero |

### Striscia

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Guadagno | Intero, da −144 000 a 24 000 | 0 |
| 2 | Pan | Intero, da −1000 a 1000 | 0 |
| 3 | Muta | Vero o falso | Falso |

### Mandata

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Bus | 16 byte | Obbligatorio |
| 2 | Guadagno | Intero | 0 |
| 3 | Presa prima della striscia | Vero o falso | Falso (dopo) |

### Uscita

Uno e uno solo dei due campi. «Nessuna uscita» è il campo assente nella traccia o nel bus.

| N. | Campo | Tipo |
| --- | --- | --- |
| 1 | Un bus | 16 byte |
| 2 | Il primo canale della scheda, da 1 | Intero |

### Ingresso

O il campo 1, o il campo 2 con o senza il 3.

| N. | Campo | Tipo |
| --- | --- | --- |
| 1 | Il primo canale della scheda, da 1 | Intero |
| 2 | Una porta MIDI | Intero |
| 3 | Un solo canale di quella porta, 1–16 | Intero; se manca, tutti |

### Nodo

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Identificativo | 16 byte | Obbligatorio |
| 2 | Tipo, con il nome con cui il motore lo conosce | Testo | Obbligatorio |
| 3 | Parametri, in ordine di numero | Lista di mappe: 1 numero, 2 valore | Nessuno |
| 4 | Ritardo dichiarato, in campioni | Intero | 0 |
| 5 | Escluso dalla catena | Vero o falso | Falso |

### Curva

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Bersaglio | Mappa: 1 che cosa (0 guadagno, 1 pan, 2 muto, 3 parametro di un nodo); 2 il nodo; 3 il numero del parametro | Obbligatorio |
| 2 | Punti, in ordine di posizione | Lista di mappe: 1 posizione, 2 valore, 3 forma (0 gradino, 1 retta) | Obbligatorio, almeno uno. Forma: gradino |

### Clip

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Identificativo | 16 byte | Obbligatorio |
| 2 | Risorsa | 16 byte | Obbligatorio |
| 3 | Dove comincia, sull'orologio della traccia | Posizione | Obbligatorio |
| 4 | Da dove comincia nella risorsa | Intero: campioni della risorsa per l'audio, tick per il MIDI | 0 |
| 5 | Lunghezza, nella stessa unità | Intero, più di 0 | Obbligatorio |
| 6 | Guadagno | Intero | 0 |
| 7 | Dissolvenza all'inizio | Intero | 0 |
| 8 | Dissolvenza alla fine | Intero | 0 |
| 9 | Muta | Vero o falso | Falso |

## Risorsa

| N. | Campo | Tipo | Se manca |
| --- | --- | --- | --- |
| 1 | Identificativo | 16 byte | Obbligatorio |
| 2 | Che cos'è | Intero: 0 audio, 1 MIDI | Obbligatorio |
| 3 | Lunghezza | Intero: campioni per l'audio, tick per il MIDI | Obbligatorio |
| 4 | Frequenza del file | Intero | Obbligatorio per l'audio, assente per il MIDI |
| 5 | Canali del file | Intero | Come sopra |
| 6 | Come sono scritti i campioni | Intero: 0 interi a 16 bit, 1 interi a 24 bit, 2 virgola mobile a 32 bit | Come sopra |
| 7 | Impronta BLAKE3 del file | 32 byte | Non ancora calcolata (il file è in registrazione) |
| 8 | Take | Mappa: 1 il campione del brano a cui appartiene il primo campione del file; 2 la traccia su cui è stata registrata, che può non esserci più (P2.2d) | Non è una take |

## Numeri ritirati

Nessuno.
