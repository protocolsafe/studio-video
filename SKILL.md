---
name: studio-video
description: Produire une vidéo de niveau studio (film de lancement, teaser, publicité, explainer, démo produit, clip social) en tenant seul tous les postes d'une équipe : scénario, réalisation, direction artistique, image générée, motion design, son, montage, étalonnage, mastering. HyperFrames pour composer, modèles vidéo et voix seulement si l'utilisateur engage la dépense ; studio contrôle le découpage, le budget, l'image et le son.
---

# Studio vidéo

## Quand
Quand une vidéo doit tenir la comparaison avec une production d'agence, pas un diaporama animé : lancement, publicité, teaser, film de marque, explainer, démo, déclinaisons réseaux. Pour une simple capture ou un GIF, ne pas sortir tout le studio.

## Les postes que tu tiens

| Poste | Livrable | Contrôle |
|---|---|---|
| Production | brief d'une page, budget | `studio budget`, « oui » de l'utilisateur avant toute dépense |
| Scénario | script minuté, voix off | débit ≤ 2,8 mots/s (`studio plan`) |
| Réalisation | découpage `plan.json` : scènes, plans, caméra | `studio plan` |
| Direction artistique | bible : palette, lumière, optique, grain, typographie, 3 références | même bible dans chaque prompt |
| Storyboard, animatique | animatique HyperFrames, voix témoin | planches contact relues |
| Image | plans générés, captures, archives | 3 prises par plan, choix sur planches |
| Motion design | titres, interfaces, schémas animés (HyperFrames, GSAP) | rendu image par image |
| Son | voix, musique, bruitages, mixage | sonie et crête (`studio controle`) |
| Montage, étalonnage | assemblage, raccords, grade commun | planches contact, aucun noir ni plan figé subi |
| Livraison | master, déclinaisons, sous-titres, crédits | `studio controle` conforme |

Pas de sous-agent : tu passes d'un poste à l'autre dans cette session. `studio` : `cargo run -q --release --manifest-path "${CLAUDE_SKILL_DIR}/Cargo.toml" --` (outil Rust, compilé au premier appel ; ffmpeg et ffprobe requis). Travail en cours dans un dossier temporaire ; livraison dans le dossier que l'utilisateur indique (par défaut `videos/<AAAA-MM-JJ>-<sujet>/`).

## Deux budgets
- **Sans dépense** (par défaut) : motion design HyperFrames, captures réelles du produit (Chrome), images et sons libres de droits (Wikimedia, Openverse, Pexels), voix de synthèse locale (`hyperframes tts`, Kokoro). Une vidéo très forte se fait ainsi : la direction artistique et le rythme comptent plus que les plans générés.
- **Avec dépense**, seulement si l'utilisateur la demande : plans générés (Veo, Kling, Runway, Seedance…), voix premium, musique générée. Clés lues dans l'environnement, jamais affichées ni écrites ; tarifs relevés le jour même sur la page des prix (copier `exemple-tarifs.json`) ; `studio budget` montré à l'utilisateur, puis son « oui » tapé avant le premier appel payant. Le budget accepté est un plafond : le dépasser redemande.

## Étapes
1. **Brief** (une page) : objectif, public, message unique, appel à l'action, durée, formats, contraintes de marque, ce qui est interdit. Le faire valider.
2. **Traitement et bible** : l'idée en cinq lignes, la structure (accroche en 2 s, tension, bascule, preuve, appel), la bible visuelle. Proposer deux pistes contrastées, l'utilisateur choisit.
3. **Script et découpage** : `plan.json` sur le modèle d'`exemple-plan.json` (sources : `genere`, `image`, `motion`, `capture`, `banque`, `tournage`). Chaque plan dit sa valeur (large, moyen, gros plan), son mouvement de caméra, sa lumière, sa voix et son texte. Plans générés de 3 à 8 s (limite des modèles). `studio plan plan.json` sans erreur ; ses alertes se traitent ou se justifient. Faire valider.
4. **Animatique** : composition HyperFrames avec des aplats et la voix témoin, au bon minutage. Rendu, puis `studio planches` et relecture des images (outil Read) : lisibilité, rythme, hiérarchie. C'est ici qu'on coupe, pas après la génération.
5. **Fabrication** :
   - prompt d'un plan = sujet + action + valeur et optique + mouvement + lumière + bible (mots identiques d'un plan à l'autre) ; pour un personnage ou un produit récurrent, une image de référence partagée par tous ses plans ;
   - 3 prises par plan généré, choix sur planches contact, refus de tout plan aux mains, visages ou textes déformés ;
   - captures réelles plutôt que fausses interfaces ; aucun texte généré dans l'image : le texte vient du motion design.
6. **Son** : voix posée sur le montage, musique qui suit la structure (montée vers la bascule, résolution sur l'appel), bruitages aux coupes et aux apparitions, voix au-dessus de la musique (ducking). La musique et les sons ont une licence notée.
7. **Assemblage** dans HyperFrames : coupes franches par défaut, raccords dans le mouvement, une seule transition signature au plus ; étalonnage commun à tous les plans (`media-treatment`), grain léger pour lier génération et capture ; sous-titres incrustés pour les réseaux.
8. **Déclinaisons** : recomposer le 9:16 et le 1:1 (titres et cadrages replacés), ne jamais recadrer bêtement le 16:9.
9. **Contrôle et master** : `studio master rendu.mp4 master.mp4`, puis `studio controle master.mp4 --plan plan.json` sans erreur, puis `planches` relues une dernière fois en entier. Chaque déclinaison passe aussi.
10. **Livraison** : masters, `plan.json`, script, bible, `sources.md` (chaque image, son, musique, modèle utilisé, licence et lien), et ce qui reste simulé ou à faire tourner pour de vrai.

## HyperFrames
Composer en HTML rendu en vidéo (Apache-2.0, documentation : hyperframes.heygen.com). Toujours lancer, depuis le dossier de travail :
`DO_NOT_TRACK=1 HYPERFRAMES_NO_TELEMETRY=1 npx --yes hyperframes@0.10.15 <commande>` (`init`, `preview`, `lint`, `render`, `tts`, `transcribe`, `media-treatment`, `add <bloc>`). Version fixe : ne passer à une autre qu'à la demande de l'utilisateur. Ne jamais lancer `events` (note d'usage envoyée à HeyGen), ni `auth login`, `share` ou `cloud render` : ils engagent son compte, il les tape lui-même s'il le veut.

## Garde-fous
- Aucune personne réelle imitée (visage, voix, nom) sans son accord écrit, aucune marque tierce imitée, aucun faux témoignage ni chiffre inventé présenté comme réel.
- Contenu généré signalé quand la plateforme de diffusion l'exige.
- Rien n'est publié, envoyé ni acheté : la vidéo est livrée, l'utilisateur la diffuse.

## Réussite
Le master passe `studio controle`, les planches ne montrent ni plan raté ni texte illisible, chaque source a sa licence, et la vidéo dit son message unique dans les 5 premières secondes.
