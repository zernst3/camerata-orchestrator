//! #1735: the four rules that find their places in SQL tables read a schema written in code too.
//! Each has a planted case in a Prisma schema, a Drizzle model and a TypeORM model. The finder is
//! asked the rule, gets the schema whole, and its finding stays one problem of the rule.
//!
//! The agent is the scripted stand-in: how well a real model judges the schema is not proven here.

use super::*;

const MONEY: &str = "SQL-MONEY-FLOAT-1";
const ZONE: &str = "SQL-TIMESTAMPTZ-1";
const CLOSED_SET: &str = "SQL-ENUM-TEXT-CONSTRAINT-1";
const CASCADE: &str = "SQL-FK-CASCADE-FINANCIAL-1";

const PRISMA: &str = "datasource db {
  provider = \"postgresql\"
}

model Invoice {
  id        Int       @id @default(autoincrement())
  price     Float
  startedAt DateTime  @db.Timestamp(3)
  status    String
  cart      Cart      @relation(fields: [cartId], references: [id], onDelete: Cascade)
  cartId    Int
}

model Cart {
  id       Int       @id @default(autoincrement())
  invoices Invoice[]
}
";

const DRIZZLE: &str =
    "import { integer, pgTable, real, serial, text, timestamp } from 'drizzle-orm/pg-core';

export const carts = pgTable('carts', { id: serial('id').primaryKey() });

export const invoices = pgTable('invoices', {
  id: serial('id').primaryKey(),
  price: real('price').notNull(),
  startedAt: timestamp('started_at').notNull(),
  status: text('status').notNull(),
  cartId: integer('cart_id').references(() => carts.id, { onDelete: 'cascade' }),
});
";

const TYPEORM: &str = "import { Column, Entity, ManyToOne, PrimaryGeneratedColumn } from 'typeorm';
import { Cart } from './cart';

@Entity()
export class Invoice {
  @PrimaryGeneratedColumn() id: number;
  @Column('float') price: number;
  @Column('timestamp') startedAt: Date;
  @Column('text') status: string;
  @ManyToOne(() => Cart, { onDelete: 'CASCADE' }) cart: Cart;
}
";

/// A schema file, its text and for each rule the line of the schema that breaks it.
type Schema = (
    &'static str,
    &'static str,
    [(&'static str, &'static str); 4],
);

const SCHEMAS: [Schema; 3] = [
    (
        "prisma/schema.prisma",
        PRISMA,
        [
            (MONEY, "price     Float"),
            (ZONE, "startedAt DateTime  @db.Timestamp(3)"),
            (CLOSED_SET, "status    String"),
            (CASCADE, "cart      Cart      @relation(fields: [cartId], references: [id], onDelete: Cascade)"),
        ],
    ),
    (
        "src/db/schema.ts",
        DRIZZLE,
        [
            (MONEY, "price: real('price').notNull(),"),
            (ZONE, "startedAt: timestamp('started_at').notNull(),"),
            (CLOSED_SET, "status: text('status').notNull(),"),
            (CASCADE, "cartId: integer('cart_id').references(() => carts.id, { onDelete: 'cascade' }),"),
        ],
    ),
    (
        "src/invoice.entity.ts",
        TYPEORM,
        [
            (MONEY, "@Column('float') price: number;"),
            (ZONE, "@Column('timestamp') startedAt: Date;"),
            (CLOSED_SET, "@Column('text') status: string;"),
            (CASCADE, "@ManyToOne(() => Cart, { onDelete: 'CASCADE' }) cart: Cart;"),
        ],
    ),
];

/// Records the checklist and the schema as the finder could read them, then plays the script.
struct Spy {
    inner: ScriptedAgent,
    schema: String,
    seen: std::sync::Mutex<Vec<(String, String)>>,
}

#[async_trait::async_trait]
impl PieceAgent for Spy {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let checklist = room
            .read_plain("_camerata/checklist.md", 1, usize::MAX)
            .map(|r| r.text)
            .unwrap_or_default();
        let schema = room.piece_file_text(&self.schema).unwrap_or_default();
        self.seen.lock().unwrap().push((checklist, schema));
        self.inner.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.inner.follow_up(room, prior, turn, limits).await
    }

    fn release(&self, handle: &super::super::super::ConversationHandle) {
        self.inner.release(handle);
    }
}

#[tokio::test]
async fn a_schema_in_code_reaches_the_finder_whole_and_its_faults_stay_with_their_rules() {
    let (library, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    for (path, schema, planted) in SCHEMAS {
        let pairs: Vec<(String, String)> = planted
            .iter()
            .map(|(id, _)| {
                let rule = library.get_by_id(id).expect("in the library");
                let text = &rule.resolved_option(None).expect("a default").directive;
                ((*id).to_string(), text.clone())
            })
            .collect();
        let line_of = |code: &str| {
            schema
                .lines()
                .position(|l| l.trim() == code)
                .unwrap_or_else(|| panic!("{path}: {code}"))
                + 1
        };
        let mut problems = Vec::new();
        let mut citations = Vec::new();
        let mut answers = Vec::new();
        for (n, (rule, code)) in (1..).zip(planted) {
            problems.push(problem(n, path, line_of(code), "high", code));
            citations.push(json!({"n": n, "rule": rule}));
            answers.push(json!({"rule": rule, "answer": "problems", "problems": [n]}));
        }
        let spy = Spy {
            inner: ScriptedAgent::new(full_script(
                &[(path, schema.lines().count())],
                problems,
                citations,
                answers,
            )),
            schema: path.to_string(),
            seen: std::sync::Mutex::default(),
        };
        let (rows, _, _, failed, _, _) = run_with(
            &spy,
            &[(path.to_string(), schema.to_string())],
            &crate::scan_routing::audit_rules(&pairs, Some(&library)),
            &library,
            &options(),
        )
        .await;
        assert!(failed.is_empty(), "{path}: {failed:?}");
        let (checklist, shown) = spy.seen.lock().unwrap()[0].clone();
        // The finder reads files with line numbers in front.
        let shown: String = shown
            .lines()
            .map(|l| l.split_once('\t').map_or(l, |(_, code)| code).to_string() + "\n")
            .collect();
        assert_eq!(
            shown, schema,
            "{path}: the schema is in the finder's part, whole"
        );
        for (rule, code) in planted {
            assert!(
                checklist.contains(&format!("## {rule}: ")),
                "{path}: {rule}"
            );
            let rows: Vec<_> = rows.iter().filter(|f| f.rule_id == rule).collect();
            assert_eq!(rows.len(), 1, "{path}: {rule}: {rows:?}");
            assert_eq!(rows[0].line, line_of(code), "{path}: {rule}");
        }
    }
}

/// The money rule's own words name the floating types of a schema written in code, so the finder
/// does not have to know them. (Each type was read on the publisher's page.)
#[tokio::test]
async fn the_money_rule_names_the_types_of_the_libraries() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let rule = library.get_by_id(MONEY).expect("in the library");
    let text = &rule.resolved_option(None).expect("a default").directive;
    for words in [
        "`Float` in Prisma",
        "`real` or `doublePrecision` in Drizzle",
        "`float` in TypeORM",
        "`FLOAT` in Sequelize",
        "`Double` in Mongoose",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
}
