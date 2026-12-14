use super::*;

// UnityPlayer.dll (1.44.0 / 1.44.1, PDB 1F32F94F58E7402798BD72478D615C40 1) run under an emulator: CalculateObliqueMatrix
// on SetPerspective's matrix ([p00, p11, near, far, plane, its row 2, the reversed-Z D3D device z row]) and
// InvertMatrix4x4_Full ([16 in, 16 out], column-major).

const OBLIQUE: [[u32; 16]; 16] = [
    [
        0x3f1fb1eb, 0x3f988b62, 0x3c23d70a, 0x469c4000, 0xbd7db466, 0xbf6d1338, 0xbebe93ee,
        0xbf4b6d3e, 0xbdcb334c, 0xbfbde195, 0x3eceb84e, 0xbfa2ee5e, 0x3d4b334c, 0x3f3de195,
        0xbf33ae14, 0x3f22ee5e,
    ],
    [
        0x3f681846, 0x3fddb3d8, 0x3c23d70a, 0x469c4000, 0x3ed659ba, 0xbf1a3112, 0x3f2dfed1,
        0xbf9297e4, 0x40ce6fd5, 0xc1147fc1, 0x41379254, 0xc18d2e64, 0xc04e6fd5, 0x40947fc1,
        0xc0c79254, 0x410d2e64,
    ],
    [
        0x3ecab018, 0x3f419cbf, 0x3c23d70a, 0x469c4000, 0x3e47afa8, 0xbf7ab3c7, 0x3d5dd419,
        0xbf706267, 0x3e666ac2, 0xbf90a464, 0x3f87ffbc, 0xbf8ab074, 0xbde66ac2, 0x3f10a464,
        0xbf83ffde, 0x3f0ab074,
    ],
    [
        0x3f100000, 0x3f800000, 0x3c23d70a, 0x469c4000, 0xbd971435, 0xbf70edc8, 0x3ea8e902,
        0xbf8254e4, 0xbe4b85cf, 0xc02247f0, 0x3ff1c597, 0xc02f92c9, 0x3dcb85cf, 0x3fa247f0,
        0xbfb8e2cc, 0x3faf92c9,
    ],
    [
        0x3f796a53, 0x3fddb3d8, 0x3c23d70a, 0x469c4000, 0xbe3334fb, 0xbf562a4f, 0xbf04e60c,
        0xc0120664, 0xbe97a87c, 0xbfb53e10, 0x3df88090, 0xc0772778, 0x3e17a87c, 0x3f353e10,
        0xbf0f8809, 0x3ff72778,
    ],
    [
        0x3f4b751b, 0x3fb4d9df, 0x3c23d70a, 0x469c4000, 0x3c64e5f8, 0xbf7c22d3, 0x3e30a9e1,
        0xbed5c1af, 0x3d531d7f, 0xc0688c2f, 0x3fd17824, 0xbfc5265c, 0xbcd31d7f, 0x3fe88c2f,
        0xbfa8bc12, 0x3f45265c,
    ],
    [
        0x3f74d188, 0x3fd99dce, 0x3c23d70a, 0x469c4000, 0xbe6245d5, 0xbf591243, 0xbef6b4f7,
        0xbf7d315d, 0xbebac0fb, 0xbfb328d1, 0x3e51860c, 0xbfd0f8e5, 0x3e3ac0fb, 0x3f3328d1,
        0xbf1a30c2, 0x3f50f8e5,
    ],
    [
        0x3fddb3d8, 0x3fddb3d8, 0x3c23d70a, 0x469c4000, 0x3eb80c4b, 0xbf30407d, 0xbf214105,
        0xbfa7ab8a, 0x3f150ae1, 0xbf8ebaac, 0xbca55d80, 0xc007c794, 0xbe950ae1, 0x3f0ebaac,
        0xbefad514, 0x3f87c794,
    ],
    [
        0x3fce385e, 0x3fce385e, 0x3c23d70a, 0x469c4000, 0x3eb3557d, 0x3f5bb638, 0x3ec0117f,
        0xbed5cae2, 0x3fef22a5, 0x40927d27, 0x40400ee0, 0xc00e8ad4, 0xbf6f22a5, 0xc0127d27,
        0xc0000770, 0x3f8e8ad4,
    ],
    [
        0x3f1fb1eb, 0x3f988b62, 0x3c23d70a, 0x469c4000, 0x3f300c01, 0xbe603ffd, 0x3f3133ac,
        0xc00c8721, 0x401439b0, 0xbf3ccf86, 0x405532a1, 0xc0eca39c, 0xbf9439b0, 0x3ebccf86,
        0xc00a9950, 0x406ca39c,
    ],
    [
        0x3e820e63, 0x3f3781ea, 0x3e820dd1, 0x46bec1ae, 0xbd173c45, 0xbf799522, 0x3e60af52,
        0xc016f096, 0xbd6b383b, 0xbfc2172b, 0x3fabaea0, 0xc06ac285, 0x3ceb383b, 0x3f42172b,
        0xbf95d750, 0x3feac285,
    ],
    [
        0x3eded6c3, 0x3fa055af, 0x3f47848d, 0x47bc3007, 0xbddf68d1, 0xbf56b297, 0x3f089b02,
        0xbfe0bd85, 0xbf107e9d, 0xc08adc2b, 0x4070b46a, 0xc1115af8, 0x3e907e9d, 0x400adc2b,
        0xc0185a35, 0x40915af8,
    ],
    [
        0x3ffde035, 0x401e6688, 0x3e66d1d9, 0x474d5cd0, 0x00000000, 0xbf0fd68a, 0x3ed1b688,
        0x4015ca3f, 0x80000000, 0x40c5003e, 0xc05f3936, 0xc1cd271e, 0x00000000, 0xc045003e,
        0x3f9f3936, 0x414d271e,
    ],
    [
        0x3f1c8349, 0x3f4fd739, 0x3f33a9d0, 0x478780ba, 0x3f368f02, 0x00000000, 0xbf25a8d7,
        0xc032deaa, 0x3f4955c9, 0x00000000, 0x3e929aac, 0xc0454450, 0xbec955c9, 0x00000000,
        0xbf24a6ab, 0x3fc54450,
    ],
    [
        0x3e8bfd60, 0x3f04df60, 0x3ecc8e31, 0x477a6008, 0xbee74782, 0xbf5bee76, 0x3e765e7c,
        0x4022639c, 0xbe96d454, 0xbf0f6dcc, 0x3f941573, 0x3fd3ce11, 0x3e16d454, 0x3e8f6dcc,
        0xbf8a0aba, 0xbf53ce11,
    ],
    [
        0x3f0b4fae, 0x3f7d6604, 0x3efa221a, 0x46a6cdc9, 0x3f227331, 0x3f1b77fa, 0xbef4bfb6,
        0x3ff67ca4, 0x3f0fe79d, 0x3f09b86d, 0x3f139886, 0x3fda5918, 0xbe8fe79d, 0xbe89b86d,
        0xbf49cc43, 0xbf5a5918,
    ],
];
const INVERSE: [[u32; 32]; 8] = [
    [
        0xc0f7ec4f, 0xc10d9454, 0x3f0222d2, 0xc05dd685, 0xc1197f55, 0xc10fad3f, 0x40e2fca2,
        0x4019f7da, 0x40d11662, 0x4111995b, 0x3fe3df13, 0xc0a759cc, 0xc11c40b9, 0x40c9d962,
        0x409e9ffc, 0x3fd817e6, 0xbd7aad5a, 0x3d3f681f, 0x3d1bfe40, 0xbd981b28, 0xbc72d788,
        0xbd34f995, 0x3c18aebb, 0x3d7b7c80, 0xbd757f81, 0x3e0dd990, 0x3dc392cc, 0xbcc9da6f,
        0xbdfb33bb, 0x3ceac5dd, 0xbdc26022, 0x3bb9477d,
    ],
    [
        0xc0fe72b4, 0x40ca7ba2, 0x40a7320d, 0x3ffb0aa7, 0x400017bf, 0x407653cb, 0xbcd68498,
        0x40e90ca3, 0xc08b01cc, 0xc117772a, 0x3fbbba18, 0x3f5c22e4, 0x411f809d, 0x4026e7a8,
        0xbe0d1024, 0x400e24d9, 0xbacba1b6, 0xbd12fc7a, 0x3c7e22dd, 0x3de77fb0, 0x3ccc2e66,
        0x3c2e130e, 0xbdb9a56a, 0xbcb2322a, 0x3e275434, 0xbdf6b036, 0x3def4c65, 0x3e525e2a,
        0xbc47315a, 0x3e1082c4, 0x3d347bdb, 0xbc9a4165,
    ],
    [
        0x40f9ef94, 0x40b7dc43, 0xc038d7b4, 0x4111014f, 0xc0883ac8, 0x4046837b, 0x3e435ba8,
        0x40edc1bf, 0x40825d8b, 0x408f9aff, 0xc0fe0776, 0x410264cf, 0x40864c05, 0x3fea7481,
        0xc0ea1f8b, 0xc0e70340, 0x3da1aa9a, 0xbdfd3da1, 0xbb382cd1, 0xbd005abe, 0x3e1d8a26,
        0x3e827ea5, 0xbe6bad0e, 0x3e485473, 0x3dd7769f, 0x3d12f9c1, 0xbe202a46, 0xbbf7e80f,
        0xbcb1c04e, 0xbd32839f, 0x3dc9b423, 0xbdcba378,
    ],
    [
        0x4022ecc3, 0x40469965, 0x3feea6f4, 0xc10940ab, 0x3fbf87e3, 0x40eaa832, 0x40293ff5,
        0x41041ca7, 0xbf2cd40a, 0xc015cb65, 0x40b9bc21, 0x40be561d, 0xc0854f47, 0x4009e25f,
        0xc1069161, 0xbeb494ac, 0xbe4a1f25, 0x3d482e34, 0xbebd163c, 0xbe91070a, 0x3de633a7,
        0x3da4e5df, 0x3d63b272, 0x3db5732b, 0x3e062718, 0xbbafbd33, 0x3e4be295, 0x3d3bdb80,
        0xbdd91dfd, 0x3d2dee81, 0xbd3d492e, 0xbd2c33c2,
    ],
    [
        0xbfff47aa, 0x3fdee00b, 0xc004889e, 0x00000000, 0xc02005de, 0x3eb75d8e, 0x3f161c77,
        0x00000000, 0x00000000, 0x3ea74fc8, 0x40000000, 0xbf4f2180, 0xbf7bada3, 0x00000000,
        0xc027efc9, 0x402a69aa, 0x3d254d9c, 0xbeef73ae, 0x3e9853f1, 0x3db9263b, 0x3ef4bb99,
        0xbf025f61, 0x3f892235, 0x3ea6ae64, 0xbdf5761c, 0x3cb5e8de, 0x3f1d4250, 0x3e3f2498,
        0xbdd360e7, 0xbe1a696f, 0x3f37185f, 0x3f17c78f,
    ],
    [
        0x3fd93d20, 0x00000000, 0x00000000, 0xbfa12bfd, 0x400f9975, 0xbf54dee7, 0xc00ceb59,
        0xc00062b8, 0x00000000, 0xbfc12193, 0x40000000, 0x00000000, 0xbfd4b9a5, 0xc00786d0,
        0x4008ac9a, 0x4031b4dd, 0x3f94e299, 0xbdbf696e, 0xbf18112a, 0x3eeb7e16, 0x3ed94ecb,
        0xbec49204, 0xbea9febb, 0xbdade110, 0x3ea3f0e7, 0xbe944bdd, 0x3e7f8155, 0xbd832d7a,
        0x3f460b7b, 0xbe00ffca, 0xbf4cf77a, 0x3f1eb4ec,
    ],
    [
        0x3f000000, 0x00000000, 0x00000000, 0x3d94a871, 0x401f8a2a, 0xbffefff0, 0xbf9dbb46,
        0x3fac6fe5, 0x00000000, 0xbfc81d87, 0x40000000, 0xbfba0195, 0x00000000, 0x3f95ef30,
        0x00000000, 0xbfcc5acf, 0x3fe879d5, 0x3d16fd15, 0x3cba0f54, 0x3dbe7ab3, 0x3fdcdb05,
        0xbeb131b7, 0xbe5a5a39, 0xbc9fad23, 0x40113099, 0xbee8f956, 0x3e60e951, 0xbef622be,
        0x3fa20a7a, 0xbe8201ba, 0xbe203455, 0xbf24027c,
    ],
    [
        0xbff47257, 0xbf13530d, 0x403fb69c, 0x00000000, 0x00000000, 0x40392172, 0x00000000,
        0x00000000, 0x00000000, 0x00000000, 0x3faf9a76, 0xbfb2d866, 0xbfa7dfbd, 0x402c1869,
        0x00000000, 0x3f9d3111, 0x3f3dda73, 0x3fee1a7f, 0xbfcf4545, 0xbfebd2a0, 0x00000000,
        0x3eb0ffd4, 0x80000000, 0x80000000, 0x3f4e7f9b, 0x3fa04cb3, 0xbf84243e, 0xbf965830,
        0x3f4ac158, 0x3f9d64d4, 0xbfdd5b2c, 0xbf939e83,
    ],
];

fn f(b: u32) -> f32 {
    f32::from_bits(b)
}

#[test]
fn oblique_matches_unity_bit_for_bit() {
    for (k, v) in OBLIQUE.iter().enumerate() {
        let gl = gl_perspective(f(v[0]), f(v[1]), f(v[2]), f(v[3]));
        let o = calculate_oblique(&gl, [f(v[4]), f(v[5]), f(v[6]), f(v[7])]);
        for i in 0..16 {
            let want = if i % 4 == 2 {
                v[8 + i / 4]
            } else {
                gl[i].to_bits()
            };
            assert_eq!(o[i].to_bits(), want, "case {k} element {i}");
        }
        let z = device_z_row(&o);
        for i in 0..4 {
            assert_eq!(z[i].to_bits(), v[12 + i], "case {k} device z {i}");
        }
    }
}

#[test]
fn inverse_matches_unity_bit_for_bit() {
    for (k, v) in INVERSE.iter().enumerate() {
        let m: [f32; 16] = std::array::from_fn(|i| f(v[i]));
        let inv = invert_full(&m).unwrap();
        for i in 0..16 {
            assert_eq!(inv[i].to_bits(), v[16 + i], "case {k} element {i}");
        }
    }
    assert!(invert_full(&[0.0; 16]).is_none());
}

fn camera() -> crate::camera::Camera {
    crate::camera::Camera {
        position: Vec3::new(0.3, 1.7, -0.4),
        rotation: (glam::Quat::from_rotation_y(0.4) * glam::Quat::from_rotation_x(0.3)).normalize(),
        ..Default::default()
    }
}

#[test]
fn near_plane_is_the_reflection_plane() {
    let c = camera();
    let proj = c.projection(16.0 / 9.0);
    let (pos, up) = (Vec3::new(0.0, -0.001, 0.0), Vec3::Y);
    let m = MirrorCamera::new(c.view(), proj, c.near, c.far, pos, up);
    // the camera's x, y and w rows
    for r in [0, 1, 3] {
        assert_eq!(m.proj.row(r), proj.row(r));
    }
    let vp = m.proj * m.view;
    // reversed Z: kept where 0 <= z <= w; the near plane (z = w) on the reflection plane
    for (x, z) in [(0.5, 3.0), (-2.0, 8.0), (1.0, 30.0)] {
        let depth = |y: f32| {
            let p = vp * Vec4::new(x, y, z, 1.0);
            p.z / p.w
        };
        assert!((depth(-0.001) - 1.0).abs() < 1e-4, "{}", depth(-0.001));
        assert!(depth(0.5) < 1.0 && depth(0.5) > 0.0);
        assert!(depth(-0.5) > 1.0);
        // farther along a ray from the reflected eye: smaller depth
        let eye = m.reflection.transform_point3(c.position);
        let a = Vec3::new(x, 0.5, z);
        let p = vp * a.extend(1.0);
        let q = vp * (eye + (a - eye) * 2.0).extend(1.0);
        assert!(p.w > 0.0 && q.z / q.w < p.z / p.w);
    }
    // the reflected view and the plane, as the f32 forms within rounding
    let d = -up.dot(pos);
    let r = Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, -2.0 * d, 0.0, 1.0),
    );
    assert!(m.view.abs_diff_eq(c.view() * r, 1e-6));
    assert_eq!(m.reflection, r);
    assert_eq!(m.plane, up.extend(d));
}
