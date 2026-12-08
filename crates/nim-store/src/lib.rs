mod artifact;
mod chat;
mod entity;
mod memory;
mod message;
mod model;
mod paging;
mod recall;
mod search;
mod task;
mod types;

pub use artifact::*;
pub use chat::*;
pub use entity::*;
pub use memory::*;
pub use message::*;
pub use model::*;
pub use paging::*;
pub use recall::*;
pub use search::*;
pub use task::*;
pub use types::*;

pub use pgvector::Vector;
pub use sqlx::Error;
pub use sqlx::PgPool;
pub use sqlx::migrate;
pub use sqlx::types::Json;

#[derive(Copy, Clone)]
pub struct Storage<'a> {
    _search: SearchStorage<'a>,
    _chats: ChatStorage<'a>,
    _messages: MessageStorage<'a>,
    _chat_entities: ChatEntitiesStorage<'a>,
    _chat_artifacts: ChatArtifactsStorage<'a>,
    _artifact_annotations: ArtifactAnnotationStorage<'a>,
    _message_annotations: MessageAnnotationStorage<'a>,
    _artifacts: ArtifactStorage<'a>,
    _memory_artifacts: MemoryArtifactsStorage<'a>,
    _memory_messages: MemoryMessagesStorage<'a>,
    _message_artifacts: MessageArtifactsStorage<'a>,
    _entities: EntityStorage<'a>,
    _entity_relations: EntityRelationsStorage<'a>,
    _entity_memories: EntityMemoriesStorage<'a>,
    _memories: MemoryStorage<'a>,
    _models: ModelStorage<'a>,
    _memory_relations: MemoryRelationsStorage<'a>,
    _recalls: RecallStorage<'a>,
    _artifact_tasks: ArtifactTasksStorage<'a>,
    _chat_tasks: ChatTasksStorage<'a>,
    _message_tasks: MessageTasksStorage<'a>,
    _model_weights: ModelWeightStorage<'a>,
    _model_tasks: ModelTasksStorage<'a>,
    _task_events: TaskEventStorage<'a>,
    _tasks: TaskStorage<'a>,
    _memory_recalls: MemoryRecallsStorage<'a>,
}

impl<'a> Storage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self {
            _search: SearchStorage::new(pool),
            _chats: ChatStorage::new(pool),
            _messages: MessageStorage::new(pool),
            _chat_entities: ChatEntitiesStorage::new(pool),
            _chat_artifacts: ChatArtifactsStorage::new(pool),
            _artifact_annotations: ArtifactAnnotationStorage::new(pool),
            _message_annotations: MessageAnnotationStorage::new(pool),
            _artifacts: ArtifactStorage::new(pool),
            _memory_artifacts: MemoryArtifactsStorage::new(pool),
            _memory_messages: MemoryMessagesStorage::new(pool),
            _message_artifacts: MessageArtifactsStorage::new(pool),
            _entities: EntityStorage::new(pool),
            _entity_relations: EntityRelationsStorage::new(pool),
            _entity_memories: EntityMemoriesStorage::new(pool),
            _memories: MemoryStorage::new(pool),
            _models: ModelStorage::new(pool),
            _memory_relations: MemoryRelationsStorage::new(pool),
            _recalls: RecallStorage::new(pool),
            _artifact_tasks: ArtifactTasksStorage::new(pool),
            _chat_tasks: ChatTasksStorage::new(pool),
            _message_tasks: MessageTasksStorage::new(pool),
            _model_weights: ModelWeightStorage::new(pool),
            _model_tasks: ModelTasksStorage::new(pool),
            _task_events: TaskEventStorage::new(pool),
            _tasks: TaskStorage::new(pool),
            _memory_recalls: MemoryRecallsStorage::new(pool),
        }
    }

    pub fn search(&self) -> SearchStorage<'a> {
        self._search
    }

    pub fn chats(&self) -> ChatStorage<'a> {
        self._chats
    }

    pub fn messages(&self) -> MessageStorage<'a> {
        self._messages
    }

    pub fn chat_entities(&self) -> ChatEntitiesStorage<'a> {
        self._chat_entities
    }

    pub fn chat_artifacts(&self) -> ChatArtifactsStorage<'a> {
        self._chat_artifacts
    }

    pub fn artifact_annotations(&self) -> ArtifactAnnotationStorage<'a> {
        self._artifact_annotations
    }

    pub fn message_annotations(&self) -> MessageAnnotationStorage<'a> {
        self._message_annotations
    }

    pub fn artifacts(&self) -> ArtifactStorage<'a> {
        self._artifacts
    }

    pub fn memory_artifacts(&self) -> MemoryArtifactsStorage<'a> {
        self._memory_artifacts
    }

    pub fn memory_messages(&self) -> MemoryMessagesStorage<'a> {
        self._memory_messages
    }

    pub fn message_artifacts(&self) -> MessageArtifactsStorage<'a> {
        self._message_artifacts
    }

    pub fn entities(&self) -> EntityStorage<'a> {
        self._entities
    }

    pub fn entity_relations(&self) -> EntityRelationsStorage<'a> {
        self._entity_relations
    }

    pub fn entity_memories(&self) -> EntityMemoriesStorage<'a> {
        self._entity_memories
    }

    pub fn memories(&self) -> MemoryStorage<'a> {
        self._memories
    }

    pub fn memory_relations(&self) -> MemoryRelationsStorage<'a> {
        self._memory_relations
    }

    pub fn recalls(&self) -> RecallStorage<'a> {
        self._recalls
    }

    pub fn memory_recalls(&self) -> MemoryRecallsStorage<'a> {
        self._memory_recalls
    }

    pub fn models(&self) -> ModelStorage<'a> {
        self._models
    }

    pub fn task_events(&self) -> TaskEventStorage<'a> {
        self._task_events
    }

    pub fn tasks(&self) -> TaskStorage<'a> {
        self._tasks
    }

    pub fn chat_tasks(&self) -> ChatTasksStorage<'a> {
        self._chat_tasks
    }

    pub fn message_tasks(&self) -> MessageTasksStorage<'a> {
        self._message_tasks
    }

    pub fn model_weights(&self) -> ModelWeightStorage<'a> {
        self._model_weights
    }

    pub fn model_tasks(&self) -> ModelTasksStorage<'a> {
        self._model_tasks
    }

    pub fn artifact_tasks(&self) -> ArtifactTasksStorage<'a> {
        self._artifact_tasks
    }
}
