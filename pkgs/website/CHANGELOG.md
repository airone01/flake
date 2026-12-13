# Changelog

## [2.0.1](https://github.com/airone01/flake/compare/website-v2.0.0...website-v2.0.1) (2026-12-13)


### Bug Fixes

* **website:** replace website2 ([1a6614d](https://github.com/airone01/flake/commit/1a6614d7f87dfdb796317644231dd34a90829bcb))

## [2.0.0](https://github.com/airone01/flake/compare/website-v1.0.0...website-v2.0.0) (2026-12-03)


### ⚠ BREAKING CHANGES

* Remove module definitions and automatic imports in favor of static imports and vanilla Nix code.
* **flake:** dendritic pattern ([#290](https://github.com/airone01/flake/issues/290))

### Features

* **ai-robots-txt:** init and add to zola website config ([4ba1649](https://github.com/airone01/flake/commit/4ba164921d7dcdeb7e9ea6bfbdc5e0569ba817d9))
* **mcheads:** init w/ module and enable on traefik ([#278](https://github.com/airone01/flake/issues/278)) ([086341d](https://github.com/airone01/flake/commit/086341d51e95e64816d8043c33ca19b945a55e57))
* **website2:** init ([a14f9d4](https://github.com/airone01/flake/commit/a14f9d4828dfb38113101019272f3d39961052fc))
* **zola-386:** package theme ([1e5c37d](https://github.com/airone01/flake/commit/1e5c37d3c1d6f0b131912c35a8d130adbfc5c38d))


### Bug Fixes

* clean up some packages ([19506f0](https://github.com/airone01/flake/commit/19506f00bae7a46ccfe18df4be8674e6ca58736b))
* patch some website config issues ([#261](https://github.com/airone01/flake/issues/261)) ([a572d91](https://github.com/airone01/flake/commit/a572d916e4f58f178512daf110407cbd164aa731))
* **website:** avoid 'pkgs' usage ([dfeb511](https://github.com/airone01/flake/commit/dfeb5114e494f71d08b01f979de4bbec41cd2fd7))
* **website:** move changes to diff file ([15d1207](https://github.com/airone01/flake/commit/15d12076d418fa4fd7e4f42effe31d93c4579950))
* zola website is back ([#241](https://github.com/airone01/flake/issues/241)) ([c9d853f](https://github.com/airone01/flake/commit/c9d853fc498824fa72982d6bd7910188c5d9fe57))


### Reverts

* **flake:** a14f9d4 prebuild copy zola files ([dce7443](https://github.com/airone01/flake/commit/dce7443827d8e8ef9a882d5913668f03785897c5))


### Code Refactoring

* **flake:** dendritic pattern ([#290](https://github.com/airone01/flake/issues/290)) ([772d8e5](https://github.com/airone01/flake/commit/772d8e58f5a1643d62c2e821cb42196bb4cab955))
* remove module system ([d8a0575](https://github.com/airone01/flake/commit/d8a057535dfbb2a5b31d950511b812cd44499b08))
