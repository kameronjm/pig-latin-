//! STEP text helpers: reals, lists and the entity writer.

/// Rounds away floating-point noise (to 1e-9 of a model unit). Non-finite values become 0.
pub(crate) fn quantize(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let q = v * 1e9;
    if q.is_finite() {
        q.round() / 1e9
    } else {
        v
    }
}

/// Formats a number as a valid STEP real: always contains a '.', exponent written with 'E'.
/// Non-finite input is written as `0.`.
pub(crate) fn real(v: f64) -> String {
    // Adding 0.0 turns -0.0 into 0.0.
    let v = if v.is_finite() { v + 0.0 } else { 0.0 };
    let s = format!("{v:?}");
    if let Some(pos) = s.find('e') {
        let (mantissa, exponent) = s.split_at(pos);
        let mut m = mantissa.to_string();
        if !m.contains('.') {
            m.push('.');
        }
        format!("{m}E{}", &exponent[1..])
    } else if let Some(stripped) = s.strip_suffix('0') {
        if stripped.ends_with('.') {
            // "1500.0" -> "1500."
            stripped.to_string()
        } else {
            s
        }
    } else {
        s
    }
}

/// Formats a list of entity references as `(#1,#2)`.
pub(crate) fn list(ids: &[u64]) -> String {
    let parts: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", parts.join(","))
}

/// Accumulates `#id=BODY;` lines. Ids are sequential from 1.
pub(crate) struct Writer {
    pub(crate) text: String,
    next: u64,
    pub(crate) count: usize,
    guid_base: u64,
}

impl Writer {
    pub(crate) fn new(guid_base: u64) -> Writer {
        Writer {
            text: String::new(),
            next: 1,
            count: 0,
            guid_base,
        }
    }

    /// Appends an entity whose body is `body` (without the leading `#id=` or trailing `;`).
    pub(crate) fn add(&mut self, body: &str) -> u64 {
        let id = self.next;
        self.text.push('#');
        self.text.push_str(&id.to_string());
        self.text.push('=');
        self.text.push_str(body);
        self.text.push_str(";\n");
        self.next += 1;
        self.count += 1;
        id
    }

    /// Appends a rooted entity. The GlobalId is derived from the id the entity will get, and
    /// `build` receives it as text.
    pub(crate) fn add_rooted(&mut self, build: impl FnOnce(&str) -> String) -> u64 {
        let guid = plumb_ifc::new_global_id(self.guid_base.wrapping_add(self.next));
        let body = build(&guid);
        self.add(&body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_always_has_dot() {
        assert_eq!(real(1500.0), "1500.");
        assert_eq!(real(0.0), "0.");
        assert_eq!(real(-0.0), "0.");
        assert_eq!(real(-400.0), "-400.");
        assert_eq!(real(2.5), "2.5");
        assert_eq!(real(-0.25), "-0.25");
        assert_eq!(real(1.0), "1.");
    }

    #[test]
    fn real_scientific_notation() {
        assert_eq!(real(2.5e-5), "2.5E-5");
        assert_eq!(real(1e-7), "1.E-7");
        assert_eq!(real(1e21), "1.E21");
        assert_eq!(real(-1.5e16), "-1.5E16");
        assert_eq!(real(1.0e-5), "1.E-5");
    }

    #[test]
    fn real_non_finite_is_zero() {
        assert_eq!(real(f64::NAN), "0.");
        assert_eq!(real(f64::INFINITY), "0.");
        assert_eq!(real(f64::NEG_INFINITY), "0.");
    }

    #[test]
    fn quantize_removes_noise() {
        assert_eq!(quantize(0.1 + 0.2), 0.3);
        assert_eq!(quantize(f64::NAN), 0.0);
        assert_eq!(quantize(f64::INFINITY), 0.0);
        assert_eq!(real(quantize(0.4 * 1000.0)), "400.");
    }

    #[test]
    fn list_format() {
        assert_eq!(list(&[]), "()");
        assert_eq!(list(&[3]), "(#3)");
        assert_eq!(list(&[1, 22, 333]), "(#1,#22,#333)");
    }

    #[test]
    fn writer_ids_sequential_and_counted() {
        let mut w = Writer::new(0);
        assert_eq!(w.add("IFCDIRECTION((1.,0.,0.))"), 1);
        assert_eq!(w.add("IFCDIRECTION((0.,1.,0.))"), 2);
        let g = w.add_rooted(|g| format!("IFCSLAB('{g}',$)"));
        assert_eq!(g, 3);
        assert_eq!(w.count, 3);
        assert!(w.text.starts_with("#1=IFCDIRECTION((1.,0.,0.));\n#2="));
        let line = w.text.lines().last().unwrap();
        assert_eq!(line.len(), "#3=IFCSLAB('".len() + 22 + "',$);".len());
    }
}
