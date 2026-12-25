use super::*;

pub(crate) type Grid = [f32; 16];

pub(crate) const UNIT: Grid = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

pub(crate) fn product(left: &Grid, right: &Grid) -> Grid {
    std::array::from_fn(|at| {
        let column = &right[at / 4 * 4..][..4];
        (0..4).map(|row| left[row * 4 + at % 4] * column[row]).sum()
    })
}

pub(crate) fn moved(by: [f32; 3]) -> Grid {
    let mut grid = UNIT;
    grid[12..15].copy_from_slice(&by);
    grid
}

pub(crate) fn sized(by: [f32; 3]) -> Grid {
    let mut grid = UNIT;
    for (axis, by) in by.into_iter().enumerate() {
        grid[axis * 5] = by;
    }
    grid
}

pub(crate) fn turned([x, y, z, w]: [f32; 4]) -> Grid {
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        0.0,
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        0.0,
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

pub(crate) fn place(grid: &Grid, [x, y, z]: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| {
        grid[row] * x + grid[4 + row] * y + grid[8 + row] * z + grid[12 + row]
    })
}

fn flipped(grid: &Grid) -> Grid {
    std::array::from_fn(|at| grid[at % 4 * 4 + at / 4])
}

fn inverse(grid: &Grid) -> Grid {
    let [x, y, z, from] = [0, 4, 8, 12].map(|at| [grid[at], grid[at + 1], grid[at + 2]]);
    let cross =
        |[a, b, c]: [f32; 3], [d, e, f]: [f32; 3]| [b * f - c * e, c * d - a * f, a * e - b * d];
    let rows = [cross(y, z), cross(z, x), cross(x, y)];
    let size: f32 = (0..3).map(|axis| x[axis] * rows[0][axis]).sum();
    let mut next = UNIT;
    for (row, cells) in rows.into_iter().enumerate() {
        for (column, cell) in cells.into_iter().enumerate() {
            next[column * 4 + row] = cell / size;
        }
    }
    product(&next, &moved(from.map(|part| -part)))
}

fn chained([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn around(angle: f32, axis: [f32; 3]) -> [f32; 4] {
    let (sin, cos) = (angle * 0.5).sin_cos();
    let size = axis.iter().map(|part| part * part).sum::<f32>().sqrt();
    let [x, y, z] = axis.map(|part| part / size.max(1e-12) * sin);
    [x, y, z, cos]
}

fn axis_turn(name: &str, angles: &[f32]) -> [f32; 4] {
    let start = name.trim_end_matches(['X', 'Y', 'Z']).len();
    let axes = name.bytes().skip(start).zip(angles);
    axes.fold([0.0, 0.0, 0.0, 1.0], |spin, (axis, angle)| {
        let direction = std::array::from_fn(|at| f32::from(at == usize::from(axis - b'X')));
        chained(spin, around(*angle, direction))
    })
}

impl Vm {
    pub(crate) fn numbers(&self, given: &[Value]) -> Vec<f32> {
        let mut numbers = Vec::with_capacity(16);
        for value in given {
            match value {
                Value::Ref(id) => match &self.heap[*id as usize] {
                    Object::Vector(vector) => numbers.extend(vector),
                    Object::Spin(spin) => numbers.extend(spin),
                    Object::Matrix(grid) => numbers.extend(&**grid),
                    Object::Array(items) | Object::Instance(_, items) => {
                        numbers.extend(items.iter().map(|item| item.float()));
                    }
                    _ => {}
                },
                _ => numbers.push(value.float()),
            }
        }
        numbers
    }

    fn target(&self, kind: Sym, given: &[Value], own: Id) -> Id {
        let kind = &self.syms_text[kind as usize];
        let params = kind.rsplit_once(')').map_or("", |(params, _)| params);
        match given.last() {
            Some(Value::Ref(last)) if given.len() > 1 && !params.ends_with("fc;") => *last,
            _ => own,
        }
    }

    pub(super) fn start_shape(&self, owner: &str, args: &[Value]) -> Option<Object> {
        let numbers = self.numbers(args);
        let four = |rest: [f32; 4]| -> [f32; 4] {
            std::array::from_fn(|at| numbers.get(at).copied().unwrap_or(rest[at]))
        };
        Some(match owner {
            "org/joml/Vector3f" => match numbers[..] {
                [only] => Object::Vector([only; 3]),
                _ => {
                    let [x, y, z, _] = four([0.0; 4]);
                    Object::Vector([x, y, z])
                }
            },
            "org/joml/Quaternionf" | "org/joml/Vector4f" => {
                Object::Spin(four([0.0, 0.0, 0.0, 1.0]))
            }
            "org/joml/Matrix4f" | "org/joml/Matrix3f" => {
                Object::Matrix(Box::new(numbers.try_into().unwrap_or(UNIT)))
            }
            _ => return None,
        })
    }

    pub(super) fn on_vector(
        &mut self,
        id: Id,
        mut vector: [f32; 3],
        called: &str,
        name: Sym,
        kind: Sym,
        given: &[Value],
    ) -> Outcome {
        let numbers = self.numbers(given);
        let other = |axis: usize| match numbers[..] {
            [only] => only,
            _ => numbers.get(axis).copied().unwrap_or(0.0),
        };
        match called {
            "x" => return Ok(Value::Float(vector[0])),
            "y" => return Ok(Value::Float(vector[1])),
            "z" => return Ok(Value::Float(vector[2])),
            "length" => {
                let square: f32 = vector.iter().map(|value| value * value).sum();
                return Ok(Value::Float(square.sqrt()));
            }
            "dot" => {
                let dot = (0..3).map(|axis| vector[axis] * other(axis)).sum();
                return Ok(Value::Float(dot));
            }
            "set" => vector = std::array::from_fn(other),
            "add" => vector = std::array::from_fn(|axis| vector[axis] + other(axis)),
            "sub" => vector = std::array::from_fn(|axis| vector[axis] - other(axis)),
            "mul" => vector = std::array::from_fn(|axis| vector[axis] * other(axis)),
            "div" => vector = std::array::from_fn(|axis| vector[axis] / other(axis)),
            "zero" => vector = [0.0; 3],
            "negate" => vector = vector.map(|value| -value),
            "rotate" => {
                let spin = std::array::from_fn(other);
                vector = place(&turned(spin), vector);
            }
            "rotateX" | "rotateY" | "rotateZ" => {
                vector = place(&turned(axis_turn(called, &numbers)), vector);
            }
            "mulPosition" | "mulDirection" => {
                if let Ok(mut grid) = Grid::try_from(&numbers[..numbers.len().min(16)]) {
                    if called == "mulDirection" {
                        grid[12..15].fill(0.0);
                    }
                    vector = place(&grid, vector);
                }
            }
            "lerp" => {
                let part = given.get(1).map_or(0.0, |part| part.float());
                vector =
                    std::array::from_fn(|axis| vector[axis] + (other(axis) - vector[axis]) * part);
            }
            "normalize" => {
                let square: f32 = vector.iter().map(|value| value * value).sum();
                vector = vector.map(|value| value / square.sqrt());
            }
            _ => return self.note("vector", name, kind),
        }
        let target = self.target(kind, given, id);
        self.heap[target as usize] = Object::Vector(vector);
        Ok(Value::Ref(target))
    }

    pub(super) fn on_spin(
        &mut self,
        id: Id,
        mut spin: [f32; 4],
        called: &str,
        name: Sym,
        kind: Sym,
        given: &[Value],
    ) -> Outcome {
        let numbers = self.numbers(given);
        let other = |at: usize| numbers.get(at).copied().unwrap_or(0.0);
        let four = || std::array::from_fn(other);
        match called {
            "x" => return Ok(Value::Float(spin[0])),
            "y" => return Ok(Value::Float(spin[1])),
            "z" => return Ok(Value::Float(spin[2])),
            "w" => return Ok(Value::Float(spin[3])),
            "identity" => spin = [0.0, 0.0, 0.0, 1.0],
            "set" => spin = four(),
            "mul" => spin = chained(spin, four()),
            "premul" => spin = chained(four(), spin),
            "conjugate" | "invert" => spin = [-spin[0], -spin[1], -spin[2], spin[3]],
            "normalize" => {
                let size = spin.iter().map(|part| part * part).sum::<f32>().sqrt();
                spin = spin.map(|part| part / size.max(1e-12));
            }
            "rotationAxis" | "setAngleAxis" | "fromAxisAngleRad" => {
                spin = around(other(0), [other(1), other(2), other(3)]);
            }
            "transform" => {
                let Some(Value::Ref(vector)) = given.last() else {
                    return Ok(Value::NULL);
                };
                let placed = place(&turned(spin), [other(0), other(1), other(2)]);
                self.heap[*vector as usize] = Object::Vector(placed);
                return Ok(Value::Ref(*vector));
            }
            _ if called.starts_with("rotation") => spin = axis_turn(called, &numbers),
            _ if called.starts_with("rotateLocal") => {
                spin = chained(axis_turn(called, &numbers), spin);
            }
            _ if called.starts_with("rotate") => {
                spin = chained(spin, axis_turn(called, &numbers));
            }
            _ => return self.note("spin", name, kind),
        }
        let target = self.target(kind, given, id);
        self.heap[target as usize] = Object::Spin(spin);
        Ok(Value::Ref(target))
    }

    pub(super) fn on_matrix(
        &mut self,
        id: Id,
        grid: &Grid,
        called: &str,
        name: Sym,
        kind: Sym,
        given: &[Value],
    ) -> Outcome {
        let numbers = self.numbers(given);
        let other = |at: usize| numbers.get(at).copied().unwrap_or(0.0);
        let three = |at: usize| [other(at), other(at + 1), other(at + 2)];
        let size = match numbers[..] {
            [only] => [only; 3],
            _ => three(0),
        };
        let whole = || std::array::from_fn(other);
        let spin = || std::array::from_fn(other);
        let next = match called {
            "identity" => UNIT,
            "invert" => inverse(grid),
            "transpose" => flipped(grid),
            "set" => whole(),
            "mul" | "mulAffine" | "mulLocal" if numbers.len() >= 16 => {
                if called == "mulLocal" {
                    product(&whole(), grid)
                } else {
                    product(grid, &whole())
                }
            }
            "translate" => product(grid, &moved(three(0))),
            "translateLocal" => product(&moved(three(0)), grid),
            "translation" => moved(three(0)),
            "scale" => product(grid, &sized(size)),
            "scaling" => sized(size),
            "rotate" | "rotation" => {
                let by = match given {
                    [Value::Ref(_), ..] => spin(),
                    _ => around(other(0), three(1)),
                };
                match called {
                    "rotate" => product(grid, &turned(by)),
                    _ => turned(by),
                }
            }
            "rotateAround" => {
                let centre = three(4);
                let turn = product(&moved(centre), &turned(spin()));
                let turn = product(&turn, &moved(centre.map(|part| -part)));
                product(grid, &turn)
            }
            "transform" | "transformPosition" | "transformDirection" => {
                let Some(Value::Ref(vector)) = given.last() else {
                    return Ok(Value::NULL);
                };
                let mut grid = *grid;
                let long = matches!(self.heap[*vector as usize], Object::Spin(_));
                if called == "transformDirection" || called == "transform" && !long {
                    grid[12..15].fill(0.0);
                }
                let [x, y, z] = place(&grid, three(0));
                self.heap[*vector as usize] = match long {
                    true => Object::Spin([x, y, z, 1.0]),
                    false => Object::Vector([x, y, z]),
                };
                return Ok(Value::Ref(*vector));
            }
            _ if called.starts_with("rotation") => turned(axis_turn(called, &numbers)),
            _ if called.starts_with("rotate") => {
                product(grid, &turned(axis_turn(called, &numbers)))
            }
            _ => return self.note("matrix", name, kind),
        };
        let target = self.target(kind, given, id);
        self.heap[target as usize] = Object::Matrix(Box::new(next));
        Ok(Value::Ref(target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inverse_undoes_turning_scaling_and_moving() {
        let turn = turned(around(1.1, [1.0, 2.0, -0.5]));
        let grid = product(
            &moved([3.0, -7.0, 11.0]),
            &product(&turn, &sized([2.0, 0.5, -1.5])),
        );
        let whole = product(&grid, &inverse(&grid));
        assert!(whole.iter().zip(UNIT).all(|(a, b)| (a - b).abs() < 1e-5));
        assert_eq!(flipped(&flipped(&grid)), grid);
        assert_eq!(flipped(&grid)[12], 0.0);
        assert_eq!(flipped(&grid)[3], 3.0);
    }
}
