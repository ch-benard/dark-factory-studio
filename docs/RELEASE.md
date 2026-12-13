# Guide du workflow de release — Dark Factory Studio

Ce guide explique comment fonctionne notre processus de développement et de publication, à destination des développeurs qui rejoignent l'équipe.

## Vue d'ensemble des branches

| Branche | Rôle | Qui y pousse ? |
|---|---|---|
| `feature/*` (ou toute branche dédiée) | Développement d'une fonctionnalité ou correction | Vous, au quotidien |
| `develop` | Branche d'intégration : tout le travail validé s'y accumule | Via PR + workflows |
| `main` | Branche de release : chaque commit y correspond à une version publiée et taguée | Uniquement via la PR de release |

**Règle d'or** : on ne pousse jamais directement sur `develop` ou `main`. On travaille sur une branche dédiée, et on fusionne vers `develop` via une Pull Request.

```mermaid
gitGraph
    commit id: "travail quotidien"
    branch feature/ma-fonctionnalite
    commit id: "développement"
    checkout main
    commit id: "v0.3.0 (tag)"
    branch develop
    commit id: "chore(release): v0.3.0"
```

## 1. Développer une fonctionnalité

```powershell
# Depuis develop à jour
git checkout develop
git pull origin develop

# Créer une branche dédiée (nom explicite : feat/..., fix/...)
git checkout -b feat/mon-jolie-fonctionnalite

# Développer, commiter régulièrement
git add .
git commit -m "feat(scope): message descriptif"

# Pousser la branche
git push -u origin feat/mon-jolie-fonctionnalite
```

Conventions de commit (style *conventional commits*) :

- `feat:` nouvelle fonctionnalité
- `fix:` correction de bug
- `ci:` modification des workflows GitHub Actions
- `chore:` maintenance (réservé aux commits de bump de version, générés automatiquement)

## 2. Créer la PR vers `develop`

1. Sur GitHub, cliquer **« Contribute » → « Open pull request »** (ou le lien proposé après le premier push)
2. Vérifier : base = `develop`, compare = votre branche
3. Remplir titre et description, puis **Create pull request**
4. Attendre que la CI (`ci.yml`) passe ✅
5. Faire relire si besoin, puis **fusionner** (Squash and merge recommandé)
6. Nettoyer : `git checkout develop && git pull && git branch -d ma-branche`

À ce stade, votre travail est sur `develop` mais **rien n'est publié** : `main` bouge uniquement lors des releases.

## 3. Publier une release (déclenchement manuel)

Quand `develop` contient assez de nouveautés :

1. Aller dans **Actions → Prepare Release → Run workflow**
2. Choisir la branche **`develop`** et saisir la version **sans le `v`** (ex. `0.4.0`)
3. L'action automatiquement :
   - vérifie que le format est valide et que le tag `v0.4.0` n'existe pas
   - met à jour la version dans 4 fichiers synchronisés : `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`
   - committe `chore(release): v0.4.0` sur `develop`
   - crée la PR **« Release v0.4.0 »** : `develop → main`

## 4. Fusionner la PR de release

⚠️ **Point critique** : fusionner avec **Squash and merge** ou **Rebase and merge** — jamais « Create a merge commit ».

Pourquoi ? Le workflow `release.yml` ne déclenche une release que si le dernier commit de `main` commence par `chore(release): v`. Un merge commit aurait le message « Merge pull request #X » et la release serait ignorée.

## 5. La release se publie toute seule

Dès la fusion, `release.yml` prend le relais :

1. **Job `version`** : lit la version dans `tauri.conf.json`, vérifie que c'est un commit de release et que le tag n'existe pas
2. **Job `build`** : compile l'application sur **Windows, Ubuntu et macOS** en parallèle
3. **Publication** : crée la release GitHub `v0.4.0`, y attache les installeurs (NSIS/MSI, deb/AppImage/rpm, dmg) et le fichier `latest.json`
4. **Mise à jour automatique** : les applications installées détectent la nouvelle version via le pied de page de l'app et proposent la mise à jour (signée numériquement — les clés sont stockées dans les secrets du dépôt)

## Récapitulatif

```mermaid
graph LR
    A[Branche dédiée<br/>feat/...] -->|PR + CI| B[develop]
    B -->|Prepare Release<br/>saisir 0.4.0| C[Bump version<br/>commit sur develop]
    C -->|PR Release v0.4.0| D{Fusion<br/>squash/rebase}
    D -->|merge| E[main]
    E -->|release.yml| F[Tag v0.4.0<br/>+ installeurs<br/>+ latest.json]
    F -->|updater| G[App des utilisateurs<br/>mise à jour auto]
```

## Erreurs fréquentes et parades

| Symptôme | Cause | Parade |
|---|---|---|
| Push rejeté `non-fast-forward` | Le workflow a poussé un commit pendant que vous travailliez | `git pull --rebase origin develop` puis push |
| PR non créée par l'action | Option non activée | Settings → Actions → General → « Allow GitHub Actions to create and approve pull requests » |
| Pas de release après fusion | Merge commit utilisé, ou tag déjà existant | Refusionner en squash/rebase ; vérifier `git tag` |
| Version incohérente entre fichiers | Bump manuel oublié | Toujours passer par **Prepare Release**, jamais éditer la version à la main |