use mm_core::field::{share, Fp};
use mm_core::paillier::PublicKey;
use mm_core::proto::*;
use mm_core::timing::Recorder;
use rand::SeedableRng;
use std::time::Duration;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn main() {
    let bits: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3072);
    let reps: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);

    println!(
        "Paillier |N| = {} bits, field = 2^127-1, committee = {}",
        bits, N_COMMITTEE
    );
    println!("reps = {}\n", reps);

    let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(2024);

    let t_setup = std::time::Instant::now();
    let mut members: Vec<Member> = (0..N_COMMITTEE)
        .map(|i| Member::new(i, bits, 4 * reps + 8, i == 0, &mut rng))
        .collect();
    let pks: Vec<PublicKey> = members.iter().map(|m| m.keys.sk.public().clone()).collect();
    for m in members.iter_mut() {
        for (j, pk) in pks.iter().enumerate() {
            m.learn_peer_pk(j, pk.clone(), 2 * reps + 8, &mut rng);
        }
    }
    println!(
        "[setup, OFF critical path] keygen + randomiser pool for {} members: {:.0} ms\n",
        N_COMMITTEE,
        ms(t_setup.elapsed())
    );

    let roles = pair_roles(N_COMMITTEE);
    let mut round_max = [Duration::ZERO; 3];
    let mut per_member_tot = vec![Duration::ZERO; N_COMMITTEE];
    let mut user_tot = Duration::ZERO;

    for rep in 0..reps {
        let mut recs: Vec<Recorder> = (0..N_COMMITTEE)
            .map(|i| Recorder::new(format!("C{}", i + 1)))
            .collect();
        let mut bob = Recorder::new("Bob");

        let xs = share(Fp(1), N_COMMITTEE, &mut rng);
        let ys = share(Fp(1), N_COMMITTEE, &mut rng);
        for (i, m) in members.iter_mut().enumerate() {
            m.begin_pair(xs[i], ys[i]);
        }

        // Round A
        let mut a_msgs = Vec::new();
        for i in 0..N_COMMITTEE {
            let m = &mut members[i];
            let msg = recs[i].time("A: sample a,b + 2 Paillier enc + mask likes", || {
                m.round_a(&mut rng)
            });
            a_msgs.push(msg);
        }
        let (d, e) = open_de(&a_msgs);

        // Round B
        let mut b_msgs = Vec::new();
        for r in &roles {
            let peer = r.decrypter;
            let src = a_msgs[peer].clone();
            let m = &mut members[r.computer];
            let msg = recs[r.computer].time("B: 2 exp + combine + noise enc", || {
                m.compute_cross(peer, &src, &mut rng)
            });
            b_msgs.push(msg);
        }
        for msg in &b_msgs {
            let to = msg.to;
            let m = &mut members[to];
            recs[to].time("B: Paillier decrypt (CRT)", || m.absorb_cross(msg));
        }

        // Round C
        let mut c_msgs = Vec::new();
        for i in 0..N_COMMITTEE {
            let m = &mut members[i];
            let msg = recs[i].time("C: finalise c_i + match share", || {
                m.finalise_triple();
                m.match_share(d, e)
            });
            c_msgs.push(msg);
        }

        // User side
        let result = bob.time("reconstruct match", || reconstruct_match(&c_msgs));
        assert_eq!(result.0, 1, "match must be 1 when both like");

        let ra: Duration = (0..N_COMMITTEE)
            .map(|i| recs[i].by_phase("A: sample a,b + 2 Paillier enc + mask likes"))
            .max()
            .unwrap();
        let rb: Duration = (0..N_COMMITTEE)
            .map(|i| {
                recs[i].by_phase("B: 2 exp + combine + noise enc")
                    + recs[i].by_phase("B: Paillier decrypt (CRT)")
            })
            .max()
            .unwrap();
        let rc: Duration = (0..N_COMMITTEE)
            .map(|i| recs[i].by_phase("C: finalise c_i + match share"))
            .max()
            .unwrap();
        round_max[0] += ra;
        round_max[1] += rb;
        round_max[2] += rc;
        for i in 0..N_COMMITTEE {
            per_member_tot[i] += recs[i].total();
        }
        user_tot += bob.total();

        if rep == 0 {
            println!("--- per-phase breakdown, single run ---");
            for i in 0..N_COMMITTEE {
                println!("C{}:", i + 1);
                for ph in recs[i].phases() {
                    println!("    {:<44} {:>9.3} ms", ph, ms(recs[i].by_phase(ph)));
                }
                println!(
                    "    {:<44} {:>9.3} ms",
                    "TOTAL local compute",
                    ms(recs[i].total())
                );
            }
            println!("Bob:");
            println!(
                "    {:<44} {:>9.3} ms",
                "reconstruct match (3 field adds)",
                ms(bob.total())
            );
            println!();
        }
    }

    let n = reps as u32;
    println!("--- averages over {} runs ---", reps);
    for i in 0..N_COMMITTEE {
        println!(
            "C{} total local compute per pair : {:>9.3} ms",
            i + 1,
            ms(per_member_tot[i] / n)
        );
    }
    println!(
        "user  reconstruct               : {:>9.6} ms",
        ms(user_tot / n)
    );
    println!();
    println!("critical-path compute (sum of per-round maxima), excluding network:");
    println!("    round A : {:>9.3} ms", ms(round_max[0] / n));
    println!("    round B : {:>9.3} ms", ms(round_max[1] / n));
    println!("    round C : {:>9.3} ms", ms(round_max[2] / n));
    println!(
        "    TOTAL   : {:>9.3} ms   + 3 board round trips",
        ms((round_max[0] + round_max[1] + round_max[2]) / n)
    );
}
