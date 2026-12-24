//! Known answers for the primitives. Most vectors are go-ethereum's own.

use crate::crypto::{bn254, curve, keccak, leansphincs, modexp, ripemd, sha2};
use crate::u256::U256;
use crate::{hex, json, rlp};

fn load(name: &str) -> json::Json {
    let path = format!("{}/tests/vectors/{}", env!("CARGO_MANIFEST_DIR"), name);
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn field(v: &json::Json, key: &str) -> Vec<u8> {
    v.get(key).unwrap().bytes().unwrap()
}

#[test]
fn hashes() {
    let show = |b: &[u8]| hex::encode(b);
    assert_eq!(show(&keccak::keccak256(b"")), "c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470");
    assert_eq!(show(&keccak::keccak256(&[7u8; 136])), show(&keccak::keccak256_parts(&[&[7u8; 100], &[7u8; 36]])));
    let mut out = [0u8; 32];
    keccak::shake256(b"", &mut out);
    assert_eq!(show(&out), "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762f");
    assert_eq!(show(&sha2::sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(show(&ripemd::ripemd160(b"abc")), "8eb208f7e05d987a9b044a8e98c6b087f15a0bfc");
}

#[test]
fn leansphincs_known_answer() {
    let v = load("leansphincs_known_answer.json");
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&field(&v, "seed"));
    let key = leansphincs::PrivateKey::generate(&seed, leansphincs::Profile::Standard, 4);
    assert_eq!(key.public().to_vec(), field(&v, "pk"));
    let mut msg = [0u8; 40];
    msg.copy_from_slice(&field(&v, "msg"));
    let sig = key.sign(&msg).unwrap();
    assert_eq!(sig, field(&v, "sig"));
    assert!(leansphincs::verify(&key.public(), &msg, &sig));
    // Every byte of a signature matters.
    let mut i = 0;
    while i < sig.len() {
        let mut bad = sig.clone();
        bad[i] ^= 1;
        assert!(!leansphincs::verify(&key.public(), &msg, &bad), "byte {}", i);
        i += 97;
    }
}

#[test]
fn leansphincs_vectors() {
    let all = load("leansphincs_vectors.json");
    let all = all.array().unwrap();
    assert!(!all.is_empty());
    for v in all {
        let want = !matches!(v.get("valid"), Some(json::Json::Bool(false)));
        let got = leansphincs::verify(&field(v, "pub"), &field(v, "msg"), &field(v, "sig"));
        assert_eq!(got, want, "{}", v.get("name").unwrap().str().unwrap());
    }
}

fn precompile(name: &str, run: impl Fn(&[u8]) -> Option<Vec<u8>>) {
    let all = load(name);
    for v in all.array().unwrap() {
        let got = run(&field(v, "Input")).unwrap_or_default();
        assert_eq!(hex::encode(&got), hex::encode(&field(v, "Expected")), "{}", v.get("Name").unwrap().show());
    }
}

#[test]
fn bn254_vectors() {
    precompile("precompile_bn256Add.json", bn254::add);
    precompile("precompile_bn256ScalarMul.json", bn254::mul);
    precompile("precompile_bn256Pairing.json", |i| {
        bn254::pairing(i).map(|ok| U256::from_u64(ok as u64).to_be().to_vec())
    });
}

#[test]
fn p256_vectors() {
    precompile("precompile_p256Verify.json", |i| {
        if curve::p256_verify(i) { Some(U256::ONE.to_be().to_vec()) } else { None }
    });
}

#[cfg(feature = "ethereum")]
#[test]
fn ecdsa_round_trip() {
    use crate::crypto::secp256k1;
    let secret = hex::hash("0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80").unwrap();
    let public = secp256k1::public_key(&secret).unwrap();
    assert_eq!(hex::encode(&secp256k1::address_of(&public)), "f39fd6e51aad88f6f4ce6ab8827279cfffb92266");
    for i in 0..20u8 {
        let digest = keccak::keccak256(&[i]);
        let (odd, r, s) = secp256k1::sign(&secret, &digest).unwrap();
        assert!(s <= secp256k1::half_order());
        assert_eq!(secp256k1::recover(&digest, odd, r, s), Some(public));
    }
    // The signature that `there_is_no_way_in_for_ecdsa` gives to ECRECOVER.
    let word = |s: &str| U256::from_be(&hex::decode(s).unwrap());
    let digest = hex::hash("456e9aea5e197a1f1af7a3e85a3212fa4049a3ba34c2289b4c860fc0b0c64ef3").unwrap();
    let r = word("9242685bf161793cc25603c231bc2f568eb630ea16aa137d2664ac8038825608");
    let s = word("4f8ae3bd7535248d0bd448298cc2e2071e56992d0774dc340c368ae950852ada");
    let signer = secp256k1::recover_address(&digest, true, r, s).unwrap();
    assert_eq!(hex::encode(&signer), "7156526fbd7a3c72969b54f64e42c10fbb768c8a");
}

#[test]
fn division() {
    // Checks a = qb + r on numbers with many extreme limbs.
    let limbs = [0u64, 1, 2, u64::MAX, u64::MAX - 1, 1 << 63, (1 << 63) - 1, 0x123456789abcdef];
    let mut x = 1usize;
    let mut next = || {
        x = (x * 1103515245 + 12345) % 2147483648;
        limbs[(x >> 8) % 8]
    };
    for _ in 0..20000 {
        let a = U256([next(), next(), next(), next()]);
        let b = U256([next(), next(), next(), next()]);
        if b.is_zero() {
            continue;
        }
        let (q, r) = a.div_rem(b);
        assert!(r < b);
        assert_eq!(q.checked_mul(b).unwrap().checked_add(r).unwrap(), a);
        let m = U256([next(), next(), next(), next() | 1]);
        // (a mod m)(b mod m) = ab, and a + b - b = a
        assert_eq!(a.rem(m).mul_mod(b.rem(m), m), a.mul_mod(b, m));
        assert_eq!(a.add_mod(b, m), a.rem(m).add_mod(b.rem(m), m));
    }
    assert_eq!(U256::from_dec("340282366920938463463374607431768211456").unwrap().to_dec(), "340282366920938463463374607431768211456");
}

#[test]
fn modexp_small() {
    assert_eq!(modexp::modexp(&[3], &[5], &[7]), vec![5]);
    assert_eq!(modexp::modexp(&[2], &[1, 0], &[0, 251]), {
        let mut v = 1u32;
        for _ in 0..256 {
            v = v * 2 % 251;
        }
        vec![0, v as u8]
    });
}

#[test]
fn rlp_is_canonical() {
    for bad in ["8100", "b800", "b90000", "c102ff", "f800", "8201"] {
        assert_eq!(rlp::decode(&hex::decode(bad).unwrap()), None, "{}", bad);
    }
    let item = rlp::Item::List(vec![rlp::Item::Bytes(vec![7]), rlp::Item::Bytes(vec![1; 60]), rlp::Item::List(vec![])]);
    assert_eq!(rlp::decode(&rlp::encode(&item)), Some(item));
}

/// Runs geth's vectors through the machine itself, and checks their gas.
fn precompile_gas(address: u16, name: &str) {
    use crate::evm::{Evm, Exit, Message};
    let env = crate::evm::Env {
        chain_id: 1,
        number: 1,
        timestamp: 1,
        coinbase: [0; 20],
        gas_limit: 1,
        base_fee: U256::ZERO,
        randomness: [0; 32],
        blob_base_fee: U256::ZERO,
        hashes: std::sync::Arc::new(Vec::new()),
        // ECRECOVER only finds signers in the build for Ethereum's tests.
        ethereum: cfg!(feature = "ethereum"),
    };
    let mut to = [0u8; 20];
    to[18..].copy_from_slice(&address.to_be_bytes());
    for v in load(name).array().unwrap() {
        let shown = v.get("Name").unwrap().show();
        let mut state = crate::state::State::new(crate::state::World::new());
        let tx = crate::tx::Tx::default();
        let mut evm = Evm::new(&mut state, &env, &tx, U256::ZERO);
        let done = evm.call(Message {
            caller: [0; 20],
            address: to,
            code_address: to,
            value: U256::ZERO,
            transfers: false,
            input: field(v, "Input"),
            gas: 1 << 40,
            is_static: true,
            depth: 0,
        });
        match v.get("Expected") {
            Some(want) => {
                let want = if address == 1 && !env.ethereum { Vec::new() } else { want.bytes().unwrap() };
                assert_eq!(done.exit, Exit::Success(want), "{}", shown);
                let gas = v.get("Gas").and_then(|g| g.u64()).unwrap();
                assert_eq!((1 << 40) - done.gas_left, gas, "{}", shown);
            }
            None => assert!(matches!(done.exit, Exit::Halt(_)), "{}", shown),
        }
    }
}

#[test]
fn precompiles_cost_what_they_do_in_geth() {
    precompile_gas(1, "precompile_ecRecover.json");
    precompile_gas(5, "precompile_modexp_eip7883.json");
    precompile_gas(6, "precompile_bn256Add.json");
    precompile_gas(7, "precompile_bn256ScalarMul.json");
    precompile_gas(8, "precompile_bn256Pairing.json");
    precompile_gas(9, "precompile_blake2F.json");
    precompile_gas(9, "precompile_fail-blake2f.json");
    precompile_gas(0x100, "precompile_p256Verify.json");
}

#[test]
fn written_out_field_constants() {
    let (is, want) = bn254::field_constants();
    assert_eq!((is.m, is.inv, is.r2, is.one), (want.m, want.inv, want.r2, want.one));
}

#[test]
fn two_programs_can_not_share_a_key_file() {
    let path = format!("{}/yin-key-test-{}.key", std::env::temp_dir().display(), std::process::id());
    let mut first = crate::keys::Signer::create(&path, [4; 32], leansphincs::Profile::Standard).unwrap();
    first.sign(&[1; 40]).unwrap();
    let mut second = crate::keys::Signer::open(&path).unwrap();
    assert_eq!(second.remaining(), first.remaining());
    second.sign(&[2; 40]).unwrap();
    assert!(first.sign(&[3; 40]).is_err());
    second.sign(&[3; 40]).unwrap();
    // The count in the file is the number of signatures that left the module.
    let third = crate::keys::Signer::open(&path).unwrap();
    assert_eq!(third.remaining(), leansphincs::Profile::Standard.limit() - 3);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn pages_escape_what_others_wrote() {
    let mut page = crate::html::Html::new();
    page.fill("<b title=\"{}\">{}</b>", &["\" onclick='x'", "<script>&\u{202e}"]).text("<i>");
    let want = "<b title=\"&quot; onclick=&#39;x&#39;\">&lt;script&gt;&amp;\u{fffd}</b>&lt;i&gt;";
    assert_eq!(page.show(), want);
}

#[test]
fn amounts_are_exact_in_both_directions() {
    use crate::html::{about, parse_units, units};
    let big = |t: &str| U256::from_dec(t).unwrap();
    for (text, wei) in [("0", "0"), ("1.5", "1500000000000000000"), ("0.000000000000000001", "1")] {
        assert_eq!(parse_units(text, 18), Some(big(wei)));
        assert_eq!(units(big(wei), 18), text);
    }
    assert_eq!(units(big("1234567890000000000000000"), 18), "1\u{202f}234\u{202f}567.89");
    assert_eq!(parse_units("1\u{202f}234\u{202f}567.89", 18), Some(big("1234567890000000000000000")));
    assert_eq!(units(U256::MAX, 0).replace('\u{202f}', ""), U256::MAX.to_dec());
    assert_eq!(about(big("1234567890000000000"), 18, 5), "~1.23456");
    assert_eq!(about(big("1234500000000000000"), 18, 5), "1.2345");
    assert_eq!(about(U256::ONE, 18, 5), "<0.00001");
    // What a person could mean in two ways is refused.
    for bad in ["", ".", "1,5", "-1", "1e3", "0x10", "1.2.3", "1.0000000000000000001"] {
        assert_eq!(parse_units(bad, 18), None, "{}", bad);
    }
    // More than fits must not wrap around.
    assert_eq!(parse_units(&"9".repeat(70), 18), None);
}

#[test]
fn dates_in_utc() {
    use crate::html::date;
    assert_eq!(date(0), "1970-01-01 00:00:00 UTC");
    assert_eq!(date(951_782_399), "2000-02-28 23:59:59 UTC");
    assert_eq!(date(951_782_400), "2000-02-29 00:00:00 UTC");
    assert_eq!(date(1_798_761_600), "2027-01-01 00:00:00 UTC");
}

#[test]
fn recovery_phrases_are_bip39s() {
    use crate::phrase::{decode, encode, seed};
    // From the test vectors of BIP-39.
    let vectors = [
        ([0u8; 32], format!("{}art", "abandon ".repeat(23))),
        ([0xff; 32], format!("{}vote", "zoo ".repeat(23))),
        ([0x7f; 32], format!("{}{}", "legal winner thank year wave sausage worth useful ".repeat(2), "legal winner thank year wave sausage worth title")),
        ([0x80; 32], format!("{}{}", "letter advice cage absurd amount doctor acoustic avoid ".repeat(2), "letter advice cage absurd amount doctor acoustic bless")),
    ];
    for (entropy, words) in &vectors {
        assert_eq!(encode(entropy).join(" "), *words);
        assert_eq!(decode(&format!("  {}\n", words.to_uppercase().replace(' ', " \t"))), Ok(*entropy));
    }
    assert!(decode("abandon").is_err());
    assert!(decode(&"abandon ".repeat(24)).is_err());
    assert!(decode(&format!("{}artt", "abandon ".repeat(23))).is_err());
    assert_ne!(seed(&[1; 32], 0), seed(&[1; 32], 1));
    assert_ne!(seed(&[1; 32], 0), seed(&[2; 32], 0));
}
