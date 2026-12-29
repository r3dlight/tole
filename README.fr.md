# Tôle

Réverbe à plaque pour Linux (CLAP et VST3), écrite en Rust avec NIH-plug. *[English](README.md)*

![Tôle](docs/tole.fr.png)

Une plaque n'a ni premières réflexions ni pièce : elle est dense dès le premier instant,
brillante, et garde ses graves plus longtemps que ses aigus. C'est la réverbe classique des voix
et de la caisse claire.

## Ce qu'on règle

| Réglage | Ce qu'il fait | À quoi il sert |
|---|---|---|
| Pré-délai | Temps entre le son et le début de la plaque (0 à 250 ms). | Détache la voix de sa réverbe : les consonnes passent nettes. |
| Durée | Temps que les médiums mettent à perdre 60 dB (0,3 à 8 s). | À caler sur le tempo : la queue doit être retombée avant la phrase suivante. |
| Graves, Aigus | Durée de ces bandes par rapport aux médiums. | Aigus bas : plaque sombre qui se fond. Graves hauts : plaque chaude. |
| Coupe-bas, Coupe-haut | Ce qui part vers la plaque est filtré. | Garde la basse nette, évite que la réverbe siffle sur les « s ». |
| Mouvement | La plaque bouge très légèrement. | Empêche une longue queue de sonner métallique. |
| Largeur | Largeur stéréo de la plaque. | 0 % : derrière la voix, au centre. |
| Retrait | La plaque baisse pendant que le son joue. | Une réverbe longue qui ne couvre pas les paroles. |
| Dosage | Part de la plaque dans la sortie. | 10 à 30 % sur la piste ; 100 % sur une piste d'effet. |

Le graphique montre le déclin demandé pour chaque bande ; la bande du dessous montre, sur huit
secondes, ce qui entre et ce que rend la plaque. Chaque réglage explique son utilité au survol.
Six points de départ (voix proche, ballade, caisse claire, guitare, piano, épaisseur) placent les
réglages sans toucher au dosage.

## Comment elle est faite

Le son attend le pré-délai, est filtré, puis dispersé (les aigus prennent de l'avance sur les
graves, comme dans l'acier) et densifié par quatre filtres passe-tout. Il tourne ensuite dans
seize lignes à retard qui se nourrissent les unes les autres sans perte ; chaque ligne retire à
chaque tour ce que sa longueur doit au déclin demandé dans chaque bande. Les durées affichées sont
donc celles qu'on entend : les tests les mesurent à 15 % près dans les trois bandes.

## Installer

```sh
cargo xtask bundle tole --release
cp packaging/install.sh target/bundled/ && sh target/bundled/install.sh        # CLAP, dans ~/.clap
```

`TOLE_DEMO=1 target/release/tole-standalone --backend dummy` ouvre l'interface seule, avec une
caisse claire et une note pincée dans la plaque.

## Limites connues

- Les réglages d'origine et les points de départ sont des choix chiffrés, écoutés ensuite dans
  Bitwig Studio sur une voix chantée : des points de départ, à régler à l'oreille pour chaque
  morceau.
- La queue est un peu moins lisse qu'un bruit idéal (pics de résonance 5 dB au-dessus) ; le
  mouvement l'adoucit.
- La plaque est excitée par le milieu du signal : la position stéréo de la source ne se retrouve
  pas dans la réverbe, comme sur une vraie plaque.
- `clap-validator` : les tests `state-reproducibility` échouent, comme pour tout plugin NIH-plug
  à paramètres.

Licence : GPL-3.0-or-later.
