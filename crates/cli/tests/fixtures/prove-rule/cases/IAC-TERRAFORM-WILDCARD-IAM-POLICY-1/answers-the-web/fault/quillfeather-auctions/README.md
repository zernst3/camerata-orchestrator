# Quillfeather Auctions

Online auctions of old books and maps. `infra/` holds everything that runs on AWS: the API that the
website calls and the function that closes the auctions every five minutes. The code of both is in
`functions/` in the repository of the website, which uploads a bundle for each release.

A merge to `main` applies `infra/` in the environment `production`. Nobody applies it by hand.
