# Offline preview layout: targeted validation

Tested script commit: 9539c77e1b3d1f2f6be89d3a38063ed379172dc7.
No Cargo build or application execution was used in this check.

- Packaged and extracted the committed source ZIP locally. SHA-256: `f677d9f96daed0ba55cd2c4b930dbecb5decf19a237d371d7ba56532457c643f`.
- The source ZIP audit verified 435 tracked blobs and all 680 locked crates. Both the existing native VerifyOnly invocation and VerifyOnly with an empty output directory succeeded without assembling a package.
- Used the earlier a480aa3 candidate's offline rebuilt EXE and DLL as assembly inputs. The three launcher command lines matched the ordinary package; EXE and DLL digests matched the input bytes. The source entry rejected the now-occupied output directory before building.
- Static command and PE contracts passed for Plain, Receive (synthetic QA), and PrivateReceive. Tested EXE SHA-256 values respectively: `85cbf117c020920b445d7b65b2dec8572c995af1f584e916d159f674844bec8a`, `3015a201bf526e793c36d7172d24459a4edd849dc702a8906157f3bb7cf4118d`, `5ce96db18ef3836a4aaafed9bec8a2ca076c075dc52ef613f9ff75bfce9f305d`. These are assembly fixtures, not binaries attributed to the tested script commit.
- All 19 source ZIP and inventory unit tests passed. Fresh dual builds and runtime acceptance are outside this check.
