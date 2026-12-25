# Changelog

## [1.5.0](https://github.com/airone01/flake/compare/cetus-v1.4.2...cetus-v1.5.0) (2026-12-25)


### Features

* **cetus:** samba share ([995a88c](https://github.com/airone01/flake/commit/995a88cc17054267fe9070c34fd0075f051b28ba))

## [1.4.2](https://github.com/airone01/flake/compare/cetus-v1.4.1...cetus-v1.4.2) (2026-12-25)


### Bug Fixes

* firewall trust by source ([71cf1c0](https://github.com/airone01/flake/commit/71cf1c0d51118d0e24494022b1598a2586166ed2))

## [1.4.1](https://github.com/airone01/flake/compare/cetus-v1.4.0...cetus-v1.4.1) (2026-12-21)


### Bug Fixes

* **cetus:** firewall rules for ssh ([52a729c](https://github.com/airone01/flake/commit/52a729c7157d29ea4ef8840ce76b715f7a106449))

## [1.4.0](https://github.com/airone01/flake/compare/cetus-v1.3.0...cetus-v1.4.0) (2026-12-13)


### Features

* **flake:** private mesh wireguard network ([202c48f](https://github.com/airone01/flake/commit/202c48f4db89715119d01e7ae8c6d7a9cadcbb13))

## [1.3.0](https://github.com/airone01/flake/compare/cetus-v1.2.0...cetus-v1.3.0) (2026-12-07)


### Features

* **flake:** remote builders ([577abd5](https://github.com/airone01/flake/commit/577abd594702c763d4e6c228f8b89e8f3ddf8069))
* **lstr:** http server and webhook support ([affa804](https://github.com/airone01/flake/commit/affa804cbb43bb27e2054dd261d506fd06fc0749))

## [1.2.0](https://github.com/airone01/flake/compare/cetus-v1.1.0...cetus-v1.2.0) (2026-12-06)


### Features

* **lstr:** http server and webhook support ([affa804](https://github.com/airone01/flake/commit/affa804cbb43bb27e2054dd261d506fd06fc0749))

## [1.1.0](https://github.com/airone01/flake/compare/cetus-v1.0.0...cetus-v1.1.0) (2026-12-03)


### Features

* **flake:** remote builders ([577abd5](https://github.com/airone01/flake/commit/577abd594702c763d4e6c228f8b89e8f3ddf8069))

## 1.0.0 (2026-12-03)


### ⚠ BREAKING CHANGES

* Remove module definitions and automatic imports in favor of static imports and vanilla Nix code.
* **flake:** dendritic pattern ([#290](https://github.com/airone01/flake/issues/290))
* **flake:** drop astrological naming convention arrange modules as nix options instead of conditional imports

### Features

* **cetus:** server ([#181](https://github.com/airone01/flake/issues/181)) ([da088ef](https://github.com/airone01/flake/commit/da088efd1095e0574f2bc7b54bd46e52fc152095))
* **cetus:** wake-on-lan ([#196](https://github.com/airone01/flake/issues/196)) ([2a530e6](https://github.com/airone01/flake/commit/2a530e6bde13a46c7a17b2c0f8e630739b23d683))
* **flake:** add some release-please projects ([dcf4994](https://github.com/airone01/flake/commit/dcf49945c11242e25a816c1c77c107221a8ccd20))
* **mcheads:** init w/ module and enable on traefik ([#278](https://github.com/airone01/flake/issues/278)) ([086341d](https://github.com/airone01/flake/commit/086341d51e95e64816d8043c33ca19b945a55e57))


### Bug Fixes

* **cetus:** disable boot.zfs.forceImportRoot ([54b735f](https://github.com/airone01/flake/commit/54b735fb65ea0876e88203bd284bbe26e038e4c4))
* **hercules-ci:** patches ([#186](https://github.com/airone01/flake/issues/186)) ([dd97a65](https://github.com/airone01/flake/commit/dd97a657bbcdeffddaa2187b7892864300bf5228))
* zola website is back ([#241](https://github.com/airone01/flake/issues/241)) ([c9d853f](https://github.com/airone01/flake/commit/c9d853fc498824fa72982d6bd7910188c5d9fe57))


### Code Refactoring

* **flake:** dendritic pattern ([#290](https://github.com/airone01/flake/issues/290)) ([772d8e5](https://github.com/airone01/flake/commit/772d8e58f5a1643d62c2e821cb42196bb4cab955))
* **flake:** flake parts for real ([#159](https://github.com/airone01/flake/issues/159)) ([d0df9fd](https://github.com/airone01/flake/commit/d0df9fd6fc7aac8e4df3dcc2242ed3e28b32803a))
* remove module system ([d8a0575](https://github.com/airone01/flake/commit/d8a057535dfbb2a5b31d950511b812cd44499b08))
