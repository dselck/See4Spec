use see4spec_core::ir::{GraphNode, ScopeNodeRole};

pub const CARD_WIDTH: f64 = 240.0;
pub const GHOST_WIDTH: f64 = 200.0;
pub const GHOST_HEIGHT: f64 = 78.0;
pub const GHOST_HEIGHT_TWO_LINE: f64 = 96.0;

pub fn measure_node(node: &GraphNode, role: ScopeNodeRole) -> (f64, f64) {
    if role != ScopeNodeRole::Internal {
        let title_lines = estimate_wrapped_lines(&node.name, 22, 2);
        return (
            GHOST_WIDTH,
            if title_lines > 1 {
                GHOST_HEIGHT_TWO_LINE
            } else {
                GHOST_HEIGHT
            },
        );
    }

    let mut height = 88.0;
    let title_lines = estimate_wrapped_lines(&node.name, 24, 2);
    if title_lines > 1 {
        height += 18.0;
    }

    if let Some(summary) = &node.summary {
        let sum_lines = estimate_wrapped_lines(summary, 32, 2);
        height += sum_lines as f64 * 15.0 + 4.0;
    }

    if !node.tech.is_empty() || node.health.total > 0 {
        height += 18.0;
    }

    (CARD_WIDTH, height.max(98.0))
}

fn estimate_wrapped_lines(text: &str, max_chars: usize, max_lines: usize) -> usize {
    let mut lines = 1usize;
    let mut col = 0usize;
    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if col == 0 {
            col = wlen;
        } else if col + 1 + wlen <= max_chars {
            col += 1 + wlen;
        } else {
            lines += 1;
            if lines >= max_lines {
                return max_lines;
            }
            col = wlen;
        }
    }
    lines.min(max_lines)
}
