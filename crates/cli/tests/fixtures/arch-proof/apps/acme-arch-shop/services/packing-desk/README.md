# Packing desk

The small server on the computer in the packing room. The admin area sends it the labels to print,
and the screens above the tables show what is being printed. One copy runs in a container, started
again by the host when a new version comes.

Every request names the desk's token and the badge of the person who packs. The labels wait in
memory: a label that is lost is sent again from the order's page.
