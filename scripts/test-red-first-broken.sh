#!/usr/bin/env bash
# DELIBERATELY BROKEN script test: the red first proof of the Script tests job (#1022). It is
# reverted in the next commit. A new scripts/test-*.sh is picked up by the glob with no workflow
# edit, and its failure must turn the job red.
echo "FAIL deliberately broken script test (#1022 red first proof): expected=green got=red"
exit 1
