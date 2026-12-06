# studio-video

Une skill [Claude Code](https://claude.com/claude-code) pour produire des vidéos de **niveau studio** : film de lancement, teaser, publicité, explainer, démo produit, déclinaisons réseaux. Pas un diaporama animé : l'agent tient seul tous les postes d'une équipe de production.

Par [Protocol Safe](https://www.protocol-safe.fr). Licence MIT.

## Les postes tenus

Production, scénario, réalisation, direction artistique, storyboard et animatique, image, motion design, son, montage et étalonnage, livraison. Chaque poste a son livrable et son contrôle (voir `SKILL.md`).

## Ce qu'elle fait

1. **Brief** d'une page, puis deux pistes créatives contrastées au choix.
2. **Découpage** dans un `plan.json` (scènes, plans, caméra, lumière, voix, texte), vérifié par `studio plan` : voix off pas trop rapide, texte lisible, pas trop d'images fixes, durée tenue.
3. **Animatique** avant toute génération : on coupe ici, pas après.
4. **Fabrication** avec [HyperFrames](https://github.com/heygen-com/hyperframes) (vidéo composée en HTML), de vraies captures du produit, des sons libres de droits et une voix de synthèse locale.
5. **Son, assemblage, étalonnage**, puis déclinaisons 9:16 et 1:1 recomposées (jamais un simple recadrage).
6. **Master et contrôle** : `studio master` (sonie -14 LUFS, H.264 yuv420p) puis `studio controle` (pas d'écran noir, pas d'image figée, crête sous -1 dBTP).

**Sans dépense par défaut.** Les modèles vidéo payants (Veo, Kling, Runway…) ne servent que si l'utilisateur le demande : `studio budget` chiffre la dépense et l'agent attend son « oui » avant le premier appel payant.

## Installer

```bash
git clone https://github.com/protocolsafe/studio-video ~/.claude/skills/studio-video
```

Il faut Rust et `cargo` (https://rustup.rs ; l'outil `studio` se compile au premier appel), `ffmpeg` et `ffprobe`, et Node.js pour HyperFrames (lancé par `npx`, version fixe, sans télémétrie).

## L'outil seul

```bash
cargo run -q --release -- plan exemple-plan.json
cargo run -q --release -- budget exemple-plan.json --tarifs exemple-tarifs.json
cargo run -q --release -- planches video.mp4 --dossier planches --pas 2
cargo run -q --release -- master rendu.mp4 master.mp4 --lufs -14
cargo run -q --release -- controle master.mp4 --plan exemple-plan.json
```

Codes de sortie : 0 conforme, 1 défaut trouvé, 2 erreur d'usage. Les tarifs de `exemple-tarifs.json` sont des exemples : relève les vrais prix le jour même.

## Garde-fous

Aucune personne réelle ni marque imitée, aucun faux témoignage, contenu généré signalé quand la plateforme l'exige, rien publié ni acheté par l'agent : la vidéo est livrée, l'utilisateur la diffuse.
