//! Детерминированная текстовая и Graphviz DOT сериализация [`RouteTable`].

use std::fmt::Write;

use super::route::RouteTable;

impl RouteTable {
    /// Компактный детерминированный дамп графа для логов и golden-тестов.
    ///
    /// Включает список входов/выходов каждого узла и все активные подписки
    /// с политиками переполнения и ёмкостями.
    pub fn describe(&self) -> String {
        let mut out = String::new();

        let mut nodes: Vec<_> = self.subs_of.keys().copied().collect();
        nodes.sort_by_key(|n| n.0.as_u128());

        for node in nodes {
            let mut ins: Vec<_> = self
                .subs_of
                .get(&node)
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .to_vec();
            ins.sort_by_key(|t| t.0.as_u128());

            let out_topic = self
                .topic_of
                .get(&node)
                .map(|t| t.to_string())
                .unwrap_or_else(|| "none".to_string());

            let in_list = ins
                .iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>()
                .join(", ");

            let _ = writeln!(out, "NODE {node} in=[{in_list}] out={out_topic}");
        }

        let mut topics: Vec<_> = self.topics.keys().copied().collect();
        topics.sort_by_key(|t| t.0.as_u128());

        for topic in topics {
            if let Some(subs) = self.topics.get(&topic) {
                let mut sorted: Vec<_> = subs.iter().collect();
                sorted.sort_by_key(|s| s.subscriber.0.as_u128());
                for sub in sorted {
                    let _ = writeln!(
                        out,
                        "SUB  {topic} -> {} (policy={:?}, cap={})",
                        sub.subscriber, sub.policy, sub.capacity
                    );
                }
            }
        }

        out
    }

    /// Представление графа в формате Graphviz DOT.
    pub fn describe_dot(&self) -> String {
        let mut out = String::from("digraph engine {\n");

        let mut topics: Vec<_> = self.topics.keys().copied().collect();
        topics.sort_by_key(|t| t.0.as_u128());

        for topic in topics {
            if let Some(subs) = self.topics.get(&topic) {
                for sub in subs {
                    let _ = writeln!(out, "  \"{topic}\" -> \"{}\";", sub.subscriber);
                }
            }
        }

        out.push_str("}\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::test::target_test;

    use super::*;
    use crate::engine::bus::{NodeId, Subscription, TopicId};

    #[target_test]
    fn describe_is_deterministic_and_readable() {
        let mut rt = RouteTable::new();
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let t1 = TopicId::from_u128(10);

        rt.register_node(n1, Some(t1));
        rt.register_node(n2, None);
        rt.add_subscription(Subscription::audio(n2, t1));

        let dump = rt.describe();
        assert!(dump.contains(&format!("NODE {n1} in=[] out={t1}")));
        assert!(dump.contains(&format!("NODE {n2} in=[{t1}] out=none")));
        assert!(dump.contains(&format!("SUB  {t1} -> {n2}")));

        let dot = rt.describe_dot();
        assert!(dot.starts_with("digraph engine {"));
        assert!(dot.contains(&format!("\"{t1}\" -> \"{n2}\";")));
    }
}
