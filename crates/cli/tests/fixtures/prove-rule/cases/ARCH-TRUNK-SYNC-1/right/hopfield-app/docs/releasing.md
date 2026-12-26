# How a version gets to the stores

Hopfield is in the App Store and on Google Play. A new version comes out every four weeks.

## A new version

1. `npm run release cut 5.9.0` makes the branch `release/5.9` from `main` and sends the app to the
   testers.
2. When the testers find something, repair it on `main` as always. Then `npm run release pick <commit>`
   copies the commit to the release branch and sends the testers another build.
3. `npm run release ship 5.9.0` sends the version to the stores.

## A repair of the version in the stores

Sometimes customers can't pay or can't sign in, and `main` is already full of things for the next
version.

1. `npm run release hotfix 5.9.1` makes the branch `hotfix/5.9.1` from the version in the stores.
2. Commit the repair on that branch and try it on a phone.
3. `npm run release ship 5.9.1` sends it to the stores and opens a pull request that brings the
   repair to `main`. Merge it on the same day. GitHub deletes the branch after the merge.
