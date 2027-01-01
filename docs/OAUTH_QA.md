# Recette OAuth — 1er janvier 2027

Charte : explorer l'authentification de l'overlay communautaire, les interruptions de consentement, frontières de données, expiration et révocation, avec un fournisseur Discord simulé et une guilde fictive. Aucune commande ou configuration réelle n'a été effectuée dans Discord. Time box de la recette : 10 min (03:59–04:08, Paris). Build de travail issu de `3c6bef25915415509dd56e88465edbb3c52fe5a3` ; Linux cloud, Chromium Headless et interface native Xvfb.

## Couverture et preuves

- Tests d'intégration HTTP : véritable routeur + faux fournisseur HTTP local. PKCE S256, state séparé du ticket de remise, refus d'utiliser state comme ticket, absence d'OAuth si non configuré, identité, liste limitée aux guildes autorisées, refus de guilde tierce, claim unique, replay refusé, chiffrement et AAD, accès 15 min, rotation de session, expiration/renouvellement du jeton fournisseur, sortie de guilde révoquant la reprise. Aucun fournisseur réel ni identifiant personnel utilisé.
- Recette Chromium (port local 8766, écran 840 puis 320 px) : start/pending, consentement refusé, page de callback visible, aucune fuite de ticket, `no-store` et `no-referrer`, reload/replay sans création de session, émetteur inattendu rejeté sans requête fournisseur, pas de défilement horizontal à 320 px.
- Recette native (port local 8767) : `--community`, Options → Paramètres → serveur personnalisé, clic « Se connecter avec Discord ». Le navigateur système a reçu exactement une URL Discord OAuth via un lanceur de test isolé (aucune navigation ou autorisation réelle) ; la page de refus a été parcourue avec Chromium, l'overlay est revenu à l'état déconnecté et son bouton de connexion est redevenu disponible. `/lier` reste visible.
- Défaut relevé en revue/recette : un appel à l'ancienne route logout supprimait le jeton de session mais pas l'identifiant de reprise OAuth. Test reproduit rouge puis corrigé : révocation transactionnelle de la reprise associée ; test de sortie par identifiant de reprise et dépassement de l'échéance absolue ajouté. La recette de refus/replay Chrome est également devenue une assertion d'intégration.

## Résultats automatisés

65 tests Linux tous targets, 33 tests serveur, zéro échec. Clippy `-D warnings` dans les deux configurations et rustfmt OK ; premier essai Windows réel non effectué. Test de cycle client : installation de la session/identité, renouvellement conservant le personnage actif, rejet d'un changement d'identité, absence de secret dans settings.json. Test DPAPI exécuté uniquement par CI Windows.

## Limites / suite

Auth Discord réelle, inscription du redirect URI, session conservée par DPAPI et reprise au redémarrage sur le véritable Windows de l'utilisateur restent à valider après CI et configuration de recette. Le test Windows du stockage DPAPI vérifie le chiffrement et le round-trip, pas la présence d'un compte Discord réel. Pas d'affirmation de validation SWTOR en jeu. La validation de la configuration Railway reste séparée.
