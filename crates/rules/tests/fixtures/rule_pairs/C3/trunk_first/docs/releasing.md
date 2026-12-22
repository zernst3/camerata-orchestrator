# Releasing

1. Cut `release/<version>` from `main`.
2. Merge a fix for the release into `main` first, then `git cherry-pick -x` it onto the release branch.
3. Tag the release branch. The tag starts the deployment.
