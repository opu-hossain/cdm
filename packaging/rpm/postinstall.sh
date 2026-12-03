#!/bin/sh
set -e

# Record which package manager owns this installation. The updater reads this
# marker and refuses to replace package-managed files.
mkdir -p /usr/share/cdm
printf 'rpm\n' > /usr/share/cdm/install-source
chmod 0644 /usr/share/cdm/install-source
