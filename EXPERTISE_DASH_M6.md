# StreamPro — Expertise Acquise : Téléchargement de flux DASH M6/Bedrock

> Session du 14 juillet 2026 — Analyse et téléchargement d'un replay Coupe du Monde 2026 (quart de finale) diffusé par M6 via la plateforme Bedrock.

---

## Objectif & Resultat

**Objectif :** Telecharger l'integralite du replay video (audio + video) du quart de finale Norvege/Angleterre de la Coupe du Monde 2026 diffuse sur M6.fr, et si possible le match live du soir.

### Bilan

| Composant | Statut | Detail |
|---|---|---|
| **Audio** (AAC 96kbps, 2h44) | ✅ **OK** | 115 MB telecharges avec `streampro` en ~10s |
| **Video** (H.264 1080p, 4.8 Mbps) | ❌ **KO** | Bloque par DRM Widevine L1 (notre CDM est L3) |
| **Outil Rust `streampro`** | ✅ **OK** | Downloader DASH fonctionnel (MPD parsing, telechargement parallele, progress bar) |
| **Extraction CDM Widevine** | ✅ **OK** | CDM L3 extrait d'un emulateur Android API 30 via KeyDive + Frida |
| **Obtention cles video** | ❌ **KO** | Le serveur DRMToday exige un CDM L1 (minSL=5) pour la HD. Notre L3 est rejete (HTTP 403). |

### Cause racine de l'echec video

Le token JWT d'authentification delivre par M6/DRMToday impose des politiques de securite par qualite :
- **HD (1080p)** : `WidevineM.minSL=5` → exige CDM **L1** (materiel, TEE)
- **SD** : `WidevineM.minSL=1` → autorise CDM **L3** (logiciel)

Le flux video de M6 est en 1080p uniquement → CDM L3 insuffisant → impossible de dechiffrer.

### Ce qui reste possible

- **Audio live** : streampro peut etre adapte aux flux `type="dynamic"` (live) en ~50 lignes de code
- **Video SD** (si disponible) : le CDM L3 suffirait, mais M6 ne semble pas proposer de flux SD
- **Screen recording** (OBS) : seule methode fonctionnelle pour capturer la video aujourd'hui

---

## 1. Infrastructure de streaming M6/Bedrock

### Architecture CDN
- **CDN** : AWS CloudFront (`th2-edge-02.cdn.bedrock.tech`)
- **Plateforme de streaming** : Bedrock (filiale du Groupe M6)
- **Format** : MPEG-DASH via Unified Streaming Platform (`version=1.11.20-26889`)

### Structure des URLs
```
https://{cdn-edge}.cdn.bedrock.tech/m6web/output/{hash_path}/{essence_name}.ism/{type}/{segments}
```

### Types de flux identifiés

| Suffixe ISM | Contenu | DRM | Extension de dossier |
|---|---|---|---|
| `_dash_unp_` | Audio AAC non protégé | ❌ Aucune | `/dash/` |
| `_dash_drm_software_` | Vidéo H.264 protégée | 🔒 Widevine + PlayReady | `/dash/` |

### Nomenclature des essences

```
essence_ott-{profil}-{codec}-{resolution}-{bitrate}_{date}_{hash}_{type}.ism
```

| Champ | Exemple | Signification |
|---|---|---|
| `ott` | OTT | Over-The-Top (streaming internet direct) |
| `st1` | Standard Tier 1 | Profil audio standard |
| `hd2` | HD Tier 2 | Profil vidéo HD |
| `mp4-aac` | AAC | Codec audio |
| `mp4-h264` | H.264/AVC | Codec vidéo |
| `1080` | 1920×1080 | Résolution |
| `vbr` | Variable Bitrate | Bitrate variable |
| `96000` | 96 kbps | Bitrate nominal |
| `t1` | Track 1 | Piste audio n°1 |

---

## 2. Format MPEG-DASH — Anatomie d'un MPD

### Manifeste MPD (Media Presentation Description)

#### Localisation du MPD
Dérivé de l'URL d'un segment :
```
Segment: ...ism/dash/essence_ott-...-audio1=96000-50688000.dash
MPD:     ...ism/dash/manifest.mpd        ← 200 OK ✅
MPD alt: ...ism/dash/.mpd                ← 200 OK (identique)
MPD:     ...ism/manifest                 ← 403 Forbidden ❌
MPD:     ...ism/manifest(format=mpd-time-csf) ← 400 Bad Request ❌
Master:  {hash}/manifest.mpd             ← 403 Forbidden ❌
```

**Règle** : Le MPD est servi au même niveau que les segments (`/dash/manifest.mpd`). Il n'y a pas de master MPD accessible publiquement pour les flux M6.

#### Structure XML type (VOD/static)

```xml
<MPD type="static"
     mediaPresentationDuration="PT2H44M2.133S"
     maxSegmentDuration="PT4S"
     profiles="urn:hbbtv:dash:profile:isoff-live:2012,...">
  <Period id="1" duration="PT2H44M2.133S">
    <BaseURL>dash/</BaseURL>
    <AdaptationSet contentType="audio" lang="fr"
                   mimeType="audio/mp4" codecs="mp4a.40.2">
      <SegmentTemplate timescale="48000"
          initialization="essence...-$RepresentationID$.dash"
          media="essence...-$RepresentationID$-$Time$.dash">
        <SegmentTimeline>
          <S d="144384" r="1"/>    <!-- 2 segments de 144384 -->
          <S d="143360"/>           <!-- 1 segment de 143360 -->
          ...
        </SegmentTimeline>
      </SegmentTemplate>
      <Representation id="audio1=96000" bandwidth="96000"/>
    </AdaptationSet>
  </Period>
</MPD>
```

### Résolution des URLs de segments

#### Template et variables
- `$RepresentationID$` → `audio1=96000` ou `video=4843995`
- `$Time$` → timestamp accumulé du SegmentTimeline

#### Piège du BaseURL avec Unified Streaming

Le `BaseURL` dans le MPD (`dash/`) est relatif au **point de publication ISM**, pas au fichier MPD lui-même.

```
MPD:      ...ism/dash/manifest.mpd
BaseURL:  dash/

Résolution standard (spécification DASH) :
  → ...ism/dash/dash/           ← INCORRECT (double dash/)

Résolution correcte (Unified Streaming) :
  → ...ism/dash/                ← CORRECT
```

**Solution** : Détecter si le répertoire parent du MPD se termine déjà par le BaseURL, et dans ce cas ignorer le BaseURL pour éviter la duplication.

### SegmentTimeline — Calcul des timestamps

```
Chaque <S d="144384" r="1"/> :
  - d  = durée en unités de timescale
  - r  = nombre de répétitions (r+1 segments produits)
  - time = somme des durées précédentes (premier segment : time=0)

Exemple audio :
  timescale = 48000
  <S d="144384" r="1"/>  →  2 segments × 144384/48000 = 3.008s chacun
  <S d="143360"/>        →  1 segment × 143360/48000 = 2.987s

Exemple vidéo :
  timescale = 600
  <S t="0" d="1800" r="3279"/> → 3280 segments × 1800/600 = 3s
  <S d="1272"/>                → 1 segment × 1272/600 = 2.12s
  Total: 3281 segments
```

---

## 3. DRM — Protection des flux vidéo M6

### Systèmes identifiés

| DRM | UUID | Niveau |
|---|---|---|
| **Widevine** | `EDEF8BA9-79D6-4ACE-A3C8-27DCD51D21ED` | L1 requis |
| **PlayReady** | `9A04F079-9840-4286-AB92-E65BE0885F95` | SL2000+ |

### Chiffrement
- **Schéma** : CENC (Common Encryption) `cenc`
- **KID** : `3E715D4D-3B54-5AB3-A851-F8684858E2A7` (clé d'identification, pas la clé de déchiffrement)
- **Serveur de licence PlayReady** : `lic.drmtoday.com/license-proxy-headerauth/drmtoday/RightsManager.asmx`

### Processus de déchiffrement (théorique)
1. Télécharger le MPD → extraire le PSSH et l'URL de licence
2. Initier une session CDM Widevine (Content Decryption Module)
3. Envoyer le challenge de licence au serveur
4. Recevoir les clés de déchiffrement
5. Déchiffrer chaque segment avec AES-128-CTR ou AES-128-CBC

**Note** : Les flux audio M6 sont **non protégés** (`_dash_unp_`), seule la vidéo est chiffrée.

### Indices dans les URLs
- `_dash_unp_` → **UNP**rotected (pas de DRM)
- `_dash_drm_software_` → DRM logiciel (Widevine L3/PlayReady SL2000)
- `_dash_drm_hardware_` → DRM matériel (Widevine L1) — non rencontré

---

## 4. Capture de segments depuis le player M6 (6play.fr)

### Méthode DevTools
1. Ouvrir Chrome → F12 → Onglet **Network**
2. Filtrer par `mpd` ou `manifest` ou `dash`
3. Lancer la lecture vidéo
4. Les URLs apparaissent :
   - **MPD manifest** : contient `manifest.mpd`
   - **Segments audio** : contiennent `audio1=96000-{timestamp}.dash`
   - **Segments vidéo** : contiennent `video={bitrate}-{timestamp}.dash`
5. Clic droit → Copy → Copy URL

### Indices utiles dans le trafic
- L'URL `ref=` dans les requêtes analytics contient la page source
- `youboranqs01.com` = analytics QoS Youbora (ignore)
- `nr-data.net` = analytics New Relic (ignore)

---

## 5. Outil Rust `streampro` — Détails techniques

### Stack
- **HTTP** : `reqwest` 0.12 (rustls-tls, pas de native-tls)
- **Async** : `tokio` 1.x
- **XML** : `quick-xml` 0.37 (parser streaming/SAX)
- **CLI** : `clap` 4.x (derive)
- **Progression** : `indicatif` 0.17
- **Parallélisme** : `futures::stream::buffer_unordered`

### Architecture du parser XML

**Piège critique** : `quick-xml` distingue `<tag>...</tag>` (`Event::Start` + `Event::End`) de `<tag />` (`Event::Empty`).

Les éléments `<S d="..." />` et `<Representation ... />` sont **auto-fermants** → émis comme `Event::Empty`, pas `Event::Start`.

```rust
// ✅ CORRECT : gérer les deux variantes
Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
    match tag_name {
        "S" => parse_s_element(e, &mut segments, in_segment_timeline),
        "Representation" => rep_id = parse_rep_id(e),
        // ...
    }
}
```

**Piège du `read_text()`** : Appeler `reader.read_text()` dans un handler `Start` consomme les événements suivants et peut casser le parsing. Mieux vaut utiliser un flag et capturer l'événement `Text` séparément :

```rust
// ❌ RISQUÉ
"BaseURL" => { base_url = reader.read_text(e.name())...; }

// ✅ SÛR
"BaseURL" => { in_base_url = true; }
Ok(Event::Text(ref e)) => { if in_base_url { base_url = ...; } }
Ok(Event::End(ref e)) => { "BaseURL" => in_base_url = false; }
```

**Piège des temporaires `QName`** : `e.name()` retourne une référence temporaire dans quick_xml 0.37. Pour éviter `temporary value dropped while borrowed` :

```rust
let name_bytes = e.name().as_ref().to_vec();  // Copie défensive
let tag_name = String::from_utf8_lossy(&name_bytes);
```

### Téléchargement parallèle

- **Concurrence** : `buffer_unordered(n)` — jusqu'à `n` requêtes simultanées
- **Ordre** : Les résultats sont stockés dans un `Vec<Option<Vec<u8>>>` indexé par position
- **Timeout** : 30 secondes par requête (`reqwest::Client::timeout`)
- **User-Agent** : `streampro/0.1` (obligatoire, sinon le CDN peut refuser)

### Performances mesurées

| Flux | Segments | Taille | Concurrence | Temps |
|---|---|---|---|---|
| Audio AAC 96kbps | 3 281 | 115 MB | 20 | ~10s |

### Limites actuelles
- Un seul AdaptationSet/Representation traité (le premier trouvé)
- Tous les segments sont stockés en RAM avant écriture
- Pas de gestion des flux `type="dynamic"` (live)
- Pas de support multi-pistes (pas de sélection de langue)

---

## 6. Commandes utiles

### Télécharger un flux audio M6

```bash
cargo run -- \
  --mpd "https://th2-edge-02.cdn.bedrock.tech/m6web/output/.../essence...ism/dash/manifest.mpd" \
  -o sortie.m4a \
  -j 20
```

### Tester un MPD avec curl

```bash
# Vérifier si le MPD est accessible
curl -sI -o /dev/null -w "%{http_code}\n" "{URL}/manifest.mpd"

# Récupérer le contenu complet
curl -sL "{URL}/manifest.mpd" | head -200
```

### Compiler le projet

```bash
cd streampro
cargo build --release
```

---

## 7. Résumé des découvertes clés

1. **M6/Bedrock utilise Unified Streaming Platform** pour générer les manifests DASH
2. **Les flux audio sont en clair**, les flux vidéo sont DRM-protégés (Widevine + PlayReady)
3. **Le MPD est toujours dans `/dash/manifest.mpd`** relatif au `.ism`
4. **Le `BaseURL` « dash/ » est relatif au .ism**, pas au fichier MPD → nécessite une détection spéciale
5. **Les éléments `<S>` sont auto-fermants** → `Event::Empty` dans quick-xml, pas `Event::Start`
6. **`reader.read_text()` est dangereux** dans un handler SAX → préférer les flags + `Event::Text`
7. **Le `SegmentTimeline`** avec `timescale` et attributs `d`/`r` permet de calculer l'URL de chaque segment
8. **Pas de master MPD accessible** au niveau du hash — chaque flux (audio/vidéo) a son propre MPD indépendant
9. **La durée totale** se déduit soit de `mediaPresentationDuration` soit de la somme des `d × (r+1) / timescale`
10. **Le CDN est CloudFront** — les 403 sur les répertoires sont normaux (listing désactivé)

---

## 8. Références

- Spécification MPEG-DASH : ISO/IEC 23009-1
- Unified Streaming Platform : docs.unified-streaming.com
- Widevine DRM : widevine.com
- PlayReady DRM : docs.microsoft.com/playready
- Crate quick-xml : docs.rs/quick-xml
- Crate reqwest : docs.rs/reqwest

---

## 9. Extraction CDM Widevine L3

### Approche : émulateur Android + KeyDive + Frida

#### Images système compatibles

| Image | Root ADB | Widevine | Résultat |
|---|---|---|---|
| Google APIs (sans Play Store) API 34 | ✅ Oui | ❌ Absent | Échec |
| Google Play Store API 37 | ❌ Non | ✅ APEX présent | Frida pas de root → échec |
| Google Play Store API 33 | ❌ Non | ✅ APEX présent | Frida pas de root → échec |
| **Google APIs (sans Play Store) API 30** | ✅ Oui | ✅ Présent | **Succès !** |

**Règle** : Seule l'image Google APIs API 30 (Android 11) combine root ADB et Widevine L3.

#### Étapes d'extraction

```bash
# 1. Installer l'image système et créer l'AVD
sdkmanager --install "system-images;android-30;google_apis;x86_64" "platforms;android-30"
avdmanager create avd -n Widevine30 -k "system-images;android-30;google_apis;x86_64" -d "pixel_4"

# 2. Booter l'émulateur (headless)
emulator -avd Widevine30 -no-window -no-audio -gpu swiftshader_indirect -writable-system

# 3. Installer Frida Server
pip install frida-tools keydive
# Télécharger frida-server-android-x86_64 depuis GitHub releases
adb push frida-server /data/local/tmp/frida-server
adb shell "chmod 755 /data/local/tmp/frida-server && nohup /data/local/tmp/frida-server -D &"

# 4. Passer en root (indispensable pour hook le process Widevine)
adb root

# 5. Extraire le CDM
keydive -s emulator-5554 -w -a web -o ./cdm_output
```

#### Fichiers produits
```
cdm_output/Google/sdk_gphone_x86_64/22592/{id}/
├── client_id.bin
├── google_sdk_gphone_x86_64_..._l3.wvd   ← Fichier CDM utilisable
└── private_key.pem
```

### Pièges rencontrés

**Git Bash + adb sur Windows** : Git Bash convertit les chemins Unix (`/data/local/`) en chemins Windows. Solution : `MSYS_NO_PATHCONV=1 adb ...`

**Permissions `/data/local/`** : L'utilisateur `shell` n'a pas les droits d'écriture. Utiliser `/data/local/tmp/`.

**Images Play Store = pas de root** : `adb root` échoue sur "production builds". Les images sans Play Store ont root mais pas Widevine. Seule API 30 Google APIs combine les deux.

**Version Frida** : La version de `frida-tools` (Python) doit correspondre à celle du `frida-server` (Android).

---

## 10. Serveur de licence DRMToday — Analyse

### Endpoints distincts par DRM

| DRM | Endpoint | Content-Type | Format body |
|---|---|---|---|
| **PlayReady** | `lic.drmtoday.com/license-proxy-headerauth/drmtoday/RightsManager.asmx` | `text/xml` | SOAP/XML |
| **Widevine** | `lic.drmtoday.com/license-proxy-widevine/cenc/` | `application/octet-stream` | Protobuf |

### Headers d'authentification

La requête de licence nécessite un **JWT** dans le header `x-dt-auth-token`. Ce token est généré par l'API M6/6play au chargement de la page et contient :

```json
{
  "optData": {"merchant": "m6", "sessionId": "6play", "userId": "..."},
  "crt": [{
    "assetId": "dashcenc_M6",
    "op": {
      "config": {
        "HD": {
          "PlayReady": {"minSL": 3000},
          "WidevineM": {"minSL": 5, "requireHDCP": "HDCP_V1"}
        },
        "SD": {
          "PlayReady": {"minSL": 2000},
          "WidevineM": {"minSL": 1, "requireHDCP": "HDCP_NONE"}
        },
        "VIDEO_AUDIO": {
          "PlayReady": {"minSL": 2000},
          "WidevineM": {"minSL": 1, "requireHDCP": "HDCP_NONE"}
        }
      },
      "outputProtection": {"analogue": false, "digital": false},
      "profile": {"type": "purchase"}
    }
  }],
  "iat": 1784057087
}
```

### Blocage L1/L3

- **HD (1080p)** : `WidevineM.minSL=5` → exige **L1** (matériel, TEE)
- **SD** : `WidevineM.minSL=1` → permet **L3** (logiciel)
- Notre CDM extrait est **L3** → ne peut pas déchiffrer le flux HD

Le serveur accepte l'auth token (HTTP 400 sur body dummy) mais rejette le challenge Widevine réel (HTTP 403) car le CDM L3 ne satisfait pas la politique de sécurité HD.

### Capturer le token depuis le navigateur

1. F12 → Network → filtrer par `RightsManager` ou `drmtoday`
2. Lancer la lecture → la requête POST apparaît
3. Copier le header `x-dt-auth-token` (JWT)
4. Le token a une durée de vie limitée (probablement 1-2h)

---

## 11. Script Python `get_keys.py`

Utilise `pywidevine` pour charger le CDM `.wvd` et obtenir les clés de déchiffrement :

```bash
pip install pywidevine requests
python get_keys.py
```

Le script :
1. Charge le CDM Widevine L3 depuis le fichier `.wvd`
2. Parse le PSSH du MPD pour obtenir le KID
3. Génère un challenge de licence Widevine (protobuf)
4. L'envoie au serveur DRMToday avec le header `x-dt-auth-token`
5. Parse la réponse pour extraire les clés AES-128

**Note** : Nécessite un token d'authentification frais et un CDM de niveau de sécurité suffisant pour le contenu.
